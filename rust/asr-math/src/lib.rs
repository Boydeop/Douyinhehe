//! Native FasterWhisper/NumPy feature arithmetic; no Python API or runtime calls.
use libloading::Library;
use rustfft::{FftPlanner, num_complex::Complex};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{ffi::CStr, fs::File, io::Read, path::PathBuf};

#[derive(Debug, thiserror::Error)]
#[error("{kind}: {message}")]
pub struct MathError {
    pub kind: String,
    pub message: String,
}
pub type Result<T> = std::result::Result<T, MathError>;
fn error(message: impl Into<String>) -> MathError {
    MathError {
        kind: "RuntimeError".into(),
        message: message.into(),
    }
}
fn maximum_size_error() -> MathError {
    MathError {
        kind: "ValueError".into(),
        message: "Maximum allowed size exceeded".into(),
    }
}
fn array_size_error() -> MathError {
    MathError {
        kind: "ValueError".into(),
        message: "array is too big; `arr.size * arr.dtype.itemsize` is larger than the maximum possible size.".into(),
    }
}
fn capacity<T>(count: usize) -> Result<Vec<T>> {
    if count > isize::MAX as usize / std::mem::size_of::<T>().max(1) {
        return Err(array_size_error());
    }
    let mut values = Vec::new();
    values
        .try_reserve_exact(count)
        .map_err(|failure| MathError {
            kind: "MemoryError".into(),
            message: format!("Native math allocation failed: {failure}"),
        })?;
    Ok(values)
}
fn filled<T: Clone>(count: usize, value: T) -> Result<Vec<T>> {
    let mut values = capacity(count)?;
    values.resize(count, value);
    Ok(values)
}
impl From<std::io::Error> for MathError {
    fn from(e: std::io::Error) -> Self {
        error(e.to_string())
    }
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct FeatureConfig {
    pub feature_size: usize,
    pub sampling_rate: usize,
    pub hop_length: usize,
    pub chunk_length: usize,
    pub n_fft: usize,
}
impl Default for FeatureConfig {
    fn default() -> Self {
        Self {
            feature_size: 80,
            sampling_rate: 16000,
            hop_length: 160,
            chunk_length: 30,
            n_fft: 400,
        }
    }
}
impl FeatureConfig {
    fn validate(&self) -> Result<()> {
        // Preserve the confirmed original constructor order. chunk_length=0 is
        // valid here; application transcription policy is a separate layer.
        for (zero, message) in [
            (self.hop_length == 0, "integer division or modulo by zero"),
            (self.sampling_rate == 0, "division by zero"),
            (self.n_fft == 0, "float division by zero"),
        ] {
            if zero {
                return Err(MathError {
                    kind: "ZeroDivisionError".into(),
                    message: message.into(),
                });
            }
        }
        let bins = rfftfreq_bins(self.n_fft)?;
        let frequencies = self
            .feature_size
            .checked_add(2)
            .filter(|count| *count <= isize::MAX as usize)
            .ok_or_else(maximum_size_error)?;
        // The original constructs frequencies and weights as float64 before
        // casting its filters to float32. Bound the actual intermediate type.
        if frequencies > isize::MAX as usize / std::mem::size_of::<f64>()
            || frequencies
                .checked_mul(bins)
                .is_none_or(|count| count > isize::MAX as usize / std::mem::size_of::<f64>())
        {
            return Err(array_size_error());
        }
        Ok(())
    }
}

/// The frequency-axis length produced by the pinned NumPy integer arange.
pub fn rfftfreq_bins(n_fft: usize) -> Result<usize> {
    // NumPy2.5.5 rfftfreq calls arange(0, n_fft // 2 + 1, dtype=int).
    // ctors.c::_calc_length first rounds that Python integer through double.
    // On the supported x86_64 wheels, a rounded 2^63 passes the double-valued
    // NPY_MAX_INTP check, then the signed conversion produces INT64_MIN. The
    // following length<=0 branch returns an empty array. Model this conversion
    // without invoking Rust's saturating float cast or allocating the range.
    let rounded = (n_fft / 2 + 1) as f64;
    if usize::BITS == 64 && rounded == isize::MAX as f64 {
        return Ok(0);
    }
    let bins = rounded as usize;
    if bins > isize::MAX as usize / std::mem::size_of::<isize>() {
        return Err(array_size_error());
    }
    Ok(bins)
}
#[derive(Clone, Debug, Serialize)]
pub struct Dispatch {
    complex_fma: bool,
    svml_log10: bool,
    vector_lanes: usize,
    disabled: Vec<String>,
}
impl Dispatch {
    pub fn detect() -> Result<Self> {
        let disabled = std::env::var("NPY_DISABLE_CPU_FEATURES")
            .unwrap_or_default()
            .split([',', ' ', '\t', '\r', '\n'])
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect::<Vec<_>>();
        let off = |names: &[&str]| {
            names
                .iter()
                .any(|name| disabled.iter().any(|value| value == name))
        };
        #[cfg(target_arch = "x86_64")]
        let (v3, v4) = {
            let v3 = std::is_x86_feature_detected!("avx2")
                && std::is_x86_feature_detected!("fma")
                && std::is_x86_feature_detected!("bmi1")
                && std::is_x86_feature_detected!("bmi2")
                && std::is_x86_feature_detected!("f16c")
                && std::is_x86_feature_detected!("lzcnt")
                && std::is_x86_feature_detected!("movbe");
            let v4 = v3
                && std::is_x86_feature_detected!("avx512f")
                && std::is_x86_feature_detected!("avx512dq")
                && std::is_x86_feature_detected!("avx512cd")
                && std::is_x86_feature_detected!("avx512bw")
                && std::is_x86_feature_detected!("avx512vl");
            (v3 && !off(&["X86_V3"]), v4 && !off(&["X86_V3", "X86_V4"]))
        };
        #[cfg(not(target_arch = "x86_64"))]
        let (v3, v4) = (false, false);
        Ok(Self {
            complex_fma: v3 || v4,
            svml_log10: cfg!(all(target_os = "linux", target_arch = "x86_64")) && v4,
            vector_lanes: if v4 {
                16
            } else if v3 {
                8
            } else {
                4
            },
            disabled,
        })
    }
}
// SAFETY: signatures match the compiled scalar/SVML C wrappers in native/.
unsafe extern "C" {
    fn douyin_scalar_log10(x: f32) -> f32;
    fn douyin_scalar_hypot(x: f32, y: f32) -> f32;
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    fn douyin_svml_log10(input: *const f32, stride: isize, output: *mut f32, count: usize);
}
/// NumPy's non-overlapping complex absolute. Stride is in complex elements.
/// Forward SIMD lanes/tails use scaled hypot; reverse wide-dispatch views use
/// the same scalar callback selected by the original's iterator.
pub fn complex_absolute(
    input: &[[f32; 2]],
    offset: usize,
    stride: isize,
    count: usize,
    dispatch: &Dispatch,
) -> Result<Vec<f32>> {
    validate_view(input.len(), offset, stride, count)?;
    let vector_stride = (stride as i128) * 8;
    let vector = vector_stride.abs() <= i32::MAX as i128 / (dispatch.vector_lanes as i128);
    let mut result = capacity(count)?;
    for index in 0..count {
        let at = (offset as i128 + index as i128 * stride as i128) as usize;
        let [mut re, mut im] = input[at].map(f32::abs);
        if !vector || (stride < 0 && dispatch.complex_fma) {
            // SAFETY: the linked scalar wrapper takes only initialized f32 values.
            result.push(unsafe { douyin_scalar_hypot(input[at][0], input[at][1]) });
            continue;
        }
        if re.is_infinite() || im.is_infinite() {
            re = f32::INFINITY;
            im = f32::INFINITY;
        }
        if re.is_nan() || im.is_nan() {
            re = f32::NAN;
            im = f32::NAN;
        }
        let larger = re.max(im);
        let smaller = re.min(im);
        let ratio = if larger == 0.0 || smaller.is_infinite() {
            0.0
        } else {
            smaller / larger
        };
        let square = if dispatch.complex_fma {
            ratio.mul_add(ratio, 1.0)
        } else {
            ratio * ratio + 1.0
        };
        result.push(square.sqrt() * larger);
    }
    Ok(result)
}
fn validate_view(length: usize, offset: usize, stride: isize, count: usize) -> Result<()> {
    if count == 0 {
        return Ok(());
    }
    let last = offset as i128 + (count - 1) as i128 * stride as i128;
    if offset >= length || last < 0 || last >= length as i128 {
        return Err(error("Strided input is outside its allocation"));
    }
    Ok(())
}
pub fn logarithm(
    input: &[f32],
    offset: usize,
    stride: isize,
    count: usize,
    _dispatch: &Dispatch,
) -> Result<Vec<f32>> {
    validate_view(input.len(), offset, stride, count)?;
    let mut output = filled(count, 0.0)?;
    if count == 0 {
        return Ok(output);
    }
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    if _dispatch.svml_log10 && stride >= 0 && (stride as i128 * 4).abs() <= i32::MAX as i128 / 16 {
        // SAFETY: private Dispatch comes from checked CPUID/OS state; validated views
        // bound all real lanes and output owns count floats. The C tail pads
        // temporary lanes instead of reading beyond the input allocation.
        unsafe {
            douyin_svml_log10(
                input.as_ptr().add(offset),
                stride,
                output.as_mut_ptr(),
                count,
            );
        }
        return Ok(output);
    }
    for (i, value) in output.iter_mut().enumerate() {
        let at = (offset as i128 + i as i128 * stride as i128) as usize;
        // SAFETY: the linked scalar wrapper takes a by-value initialized f32.
        *value = unsafe { douyin_scalar_log10(input[at]) };
    }
    Ok(output)
}
type Sgemm = unsafe extern "C" fn(
    i32,
    i32,
    i32,
    i64,
    i64,
    i64,
    f32,
    *const f32,
    i64,
    *const f32,
    i64,
    f32,
    *mut f32,
    i64,
);
type Sgemv = unsafe extern "C" fn(
    i32,
    i32,
    i64,
    i64,
    f32,
    *const f32,
    i64,
    *const f32,
    i64,
    f32,
    *mut f32,
    i64,
);
type Sdot = unsafe extern "C" fn(i64, *const f32, i64, *const f32, i64) -> f32;
type Info = unsafe extern "C" fn() -> *const std::ffi::c_char;
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct BlasAsset {
    pub path: PathBuf,
    pub sha256: String,
}
pub const LINUX_X86_64_OPENBLAS_SHA256: &str =
    "ad494a874a8241624183202c0313c67605d648c3b3d6807d899bd6b350347472";
pub const WINDOWS_X86_64_OPENBLAS_SHA256: &str =
    "4e39871015dc1470c682dc512497ee22cc0dd189fc35aac1d6767605843f2a7a";
pub struct PlatformAssetPin {
    pub platform: &'static str,
    pub wheel_sha256: &'static str,
    pub native_file: &'static str,
    pub native_sha256: &'static str,
}
pub fn platform_asset_pin() -> Result<PlatformAssetPin> {
    if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Ok(PlatformAssetPin {
            platform: "linux-x86_64",
            wheel_sha256: "704d819265e5d1064d932968e9ee85fff2103ccc78c05b878c06943ba27b8507",
            native_file: "libscipy_openblas64_-4b78795a.so",
            native_sha256: LINUX_X86_64_OPENBLAS_SHA256,
        })
    } else if cfg!(all(windows, target_arch = "x86_64")) {
        Ok(PlatformAssetPin {
            platform: "windows-x86_64",
            wheel_sha256: "919eb420662b0b4ba34889df503f3d5329775b0c1d5f7e5f5af4fba8315b1e30",
            native_file: "libscipy_openblas64_-4e39871015dc1470c682dc512497ee22.dll",
            native_sha256: WINDOWS_X86_64_OPENBLAS_SHA256,
        })
    } else {
        Err(error("This platform's native ASR math asset is not pinned"))
    }
}
pub struct NativeBlas {
    _library: Library,
    sgemm: Sgemm,
    sgemv: Sgemv,
    sdot: Sdot,
    pub config: String,
    pub core: String,
    pub asset: BlasAsset,
}
impl NativeBlas {
    pub fn load(asset: BlasAsset, check: &dyn Fn() -> Result<()>) -> Result<Self> {
        let mut reader = File::open(&asset.path)?;
        let mut hash = Sha256::new();
        let mut bytes = [0; 65536];
        loop {
            check()?;
            let read = reader.read(&mut bytes)?;
            if read == 0 {
                break;
            }
            hash.update(&bytes[..read]);
        }
        if hex::encode(hash.finalize()) != asset.sha256 {
            return Err(error("Pinned native OpenBLAS asset digest mismatch"));
        }
        // SAFETY: callers supply the trusted immutable native NumPy asset profile,
        // not arbitrary plugin code; its digest was checked above. The handle
        // remains owned by NativeBlas while any copied function pointer is used.
        let library = unsafe { Library::new(&asset.path) }.map_err(|e| error(e.to_string()))?;
        // SAFETY: the pinned ILP64 asset exports this exact C ABI symbol;
        // _library retains its code/data lifetime after Symbol is copied.
        let sgemm = *unsafe { library.get::<Sgemm>(b"scipy_cblas_sgemm64_\0") }
            .map_err(|e| error(e.to_string()))?;
        // SAFETY: the pinned ILP64 asset exports this exact C ABI symbol;
        // _library retains its code/data lifetime after Symbol is copied.
        let sgemv = *unsafe { library.get::<Sgemv>(b"scipy_cblas_sgemv64_\0") }
            .map_err(|e| error(e.to_string()))?;
        // SAFETY: the pinned ILP64 asset exports this exact C ABI symbol;
        // _library retains its code/data lifetime after Symbol is copied.
        let sdot = *unsafe { library.get::<Sdot>(b"scipy_cblas_sdot64_\0") }
            .map_err(|e| error(e.to_string()))?;
        // SAFETY: the pinned ILP64 asset exports this exact C ABI symbol;
        // _library retains its code/data lifetime after Symbol is copied.
        let get_config = *unsafe { library.get::<Info>(b"scipy_openblas_get_config64_\0") }
            .map_err(|e| error(e.to_string()))?;
        // SAFETY: the pinned ILP64 asset exports this exact C ABI symbol;
        // _library retains its code/data lifetime after Symbol is copied.
        let get_core = *unsafe { library.get::<Info>(b"scipy_openblas_get_corename64_\0") }
            .map_err(|e| error(e.to_string()))?;
        // SAFETY: this pinned OpenBLAS API returns a static NUL-terminated
        // configuration string while the still-owned library is loaded.
        let config = unsafe { CStr::from_ptr(get_config()) }
            .to_string_lossy()
            .into_owned();
        // SAFETY: this pinned API likewise returns a static NUL-terminated
        // core-name string; no pointer escapes the owned library lifetime.
        let core = unsafe { CStr::from_ptr(get_core()) }
            .to_string_lossy()
            .into_owned();
        if !config.contains("USE64BITINT") || !config.contains("0.3.34.237.2") {
            return Err(error(format!(
                "Unexpected pinned OpenBLAS ABI/config: {config}"
            )));
        }
        Ok(Self {
            _library: library,
            sgemm,
            sgemv,
            sdot,
            config,
            core,
            asset,
        })
    }
    pub fn mel_product(
        &self,
        left: &[f32],
        right_fortran: &[f32],
        rows: usize,
        inner: usize,
        columns: usize,
    ) -> Result<Vec<f32>> {
        if rows.checked_mul(inner) != Some(left.len())
            || inner.checked_mul(columns) != Some(right_fortran.len())
        {
            return Err(error("Matrix allocation/shape mismatch"));
        }
        let count = rows
            .checked_mul(columns)
            .filter(|n| *n <= isize::MAX as usize / 4)
            .ok_or_else(|| error("Matrix dimensions too large"))?;
        let mut output = filled(count, 0.0)?;
        // NumPy matmul.c.src has separate singleton routes; using SGEMM there
        // changes rounding. Keep its DOT/GEMV/scalar dispatch before normal GEMM.
        if rows == 0 || columns == 0 || inner == 0 {
            return Ok(output);
        }
        if rows == 1 && columns == 1 {
            let mut sum = 0.0_f64;
            let mut offset = 0;
            while offset < inner {
                let chunk = (inner - offset).min((i64::MAX / 2 + 1) as usize);
                // SAFETY: scalar-output shapes guarantee both input lengths
                // are inner; this positive chunk is within their validated
                // ranges, unit strides and ILP64 sizes. SDOT does not write them.
                sum += f64::from(unsafe {
                    (self.sdot)(
                        chunk as i64,
                        left.as_ptr().add(offset),
                        1,
                        right_fortran.as_ptr().add(offset),
                        1,
                    )
                });
                offset += chunk;
            }
            output[0] = sum as f32;
            return Ok(output);
        }
        if inner == 1 {
            for row in 0..rows {
                for column in 0..columns {
                    output[row * columns + column] += left[row] * right_fortran[column];
                }
            }
            return Ok(output);
        }
        if columns == 1 || rows == 1 {
            let (matrix, vector, outputs) = if columns == 1 {
                (left, right_fortran, rows)
            } else {
                (right_fortran, left, columns)
            };
            // The original wraps the C matrix as column-major [inner,outputs]
            // and requests Trans; all inputs/output have unit vector stride.
            // SAFETY: checked shapes bound matrix[inner*outputs], vector[inner]
            // and owned output[outputs]; all dimensions/strides fit ILP64. No
            // borrowed input overlaps the newly allocated output.
            unsafe {
                (self.sgemv)(
                    102,
                    112,
                    inner as i64,
                    outputs as i64,
                    1.0,
                    matrix.as_ptr(),
                    inner as i64,
                    vector.as_ptr(),
                    1,
                    0.0,
                    output.as_mut_ptr(),
                    1,
                );
            }
            return Ok(output);
        }
        // Same CBLAS row-major NoTrans/Trans call as NumPy C-filter x F-power matrix.
        // SAFETY: the shape checks bound C-left[rows*inner], F-right[inner*columns]
        // and owned C-output[rows*columns]. Leading dimensions describe exactly
        // those layouts, fit ILP64, and the retained handle keeps SGEMM valid.
        unsafe {
            (self.sgemm)(
                101,
                111,
                112,
                rows as i64,
                columns as i64,
                inner as i64,
                1.0,
                left.as_ptr(),
                inner as i64,
                right_fortran.as_ptr(),
                inner as i64,
                0.0,
                output.as_mut_ptr(),
                columns as i64,
            );
        }
        Ok(output)
    }
}
#[derive(Debug, Serialize)]
pub struct FeatureTensor {
    pub rows: usize,
    pub columns: usize,
    pub values: Vec<f32>,
}
pub fn mel_filters(config: &FeatureConfig) -> Result<Vec<f32>> {
    config.validate()?;
    let n = config.feature_size;
    let bins = rfftfreq_bins(config.n_fft)?;
    let mut freqs = capacity(n + 2)?;
    for i in 0..n + 2 {
        let mel = if i == n + 1 {
            45.245640471924965
        } else {
            (45.245640471924965 / (n + 1) as f64) * i as f64
        };
        freqs.push(if mel < 15.0 {
            200.0 / 3.0 * mel
        } else {
            1000.0 * ((6.4_f64.ln() / 27.0) * (mel - 15.0)).exp()
        });
    }
    let mut filters = filled(n * bins, 0.0)?;
    for mel in 0..n {
        let norm = 2.0 / (freqs[mel + 2] - freqs[mel]);
        for bin in 0..bins {
            let frequency_step = 1.0 / (config.n_fft as f64 * (1.0 / config.sampling_rate as f64));
            let freq = bin as f64 * frequency_step;
            let lower = -(freqs[mel] - freq) / (freqs[mel + 1] - freqs[mel]);
            let upper = (freqs[mel + 2] - freq) / (freqs[mel + 2] - freqs[mel + 1]);
            let weight = if lower < upper { lower } else { upper };
            filters[mel * bins + bin] = (if weight < 0.0 { 0.0 } else { weight } * norm) as f32;
        }
    }
    Ok(filters)
}
fn validate_hann_size(config: &FeatureConfig) -> Result<()> {
    let count = config
        .n_fft
        .checked_add(1)
        .filter(|count| *count <= isize::MAX as usize)
        .ok_or_else(maximum_size_error)?;
    if count > isize::MAX as usize / std::mem::size_of::<f64>() {
        return Err(array_size_error());
    }
    Ok(())
}
pub fn hann(config: &FeatureConfig) -> Result<Vec<f32>> {
    config.validate()?;
    validate_hann_size(config)?;
    let mut window = capacity(config.n_fft)?;
    for i in 0..config.n_fft {
        window.push(
            (0.5 + 0.5
                * (std::f64::consts::PI * (2.0 * i as f64 - config.n_fft as f64)
                    / config.n_fft as f64)
                    .cos()) as f32,
        );
    }
    Ok(window)
}

fn numpy_maximum(left: f32, right: f32) -> f32 {
    // NumPy maximum propagates the original NaN operand rather than selecting
    // the finite operand as Rust f32::max does. Equal values select the right
    // operand, retaining the operation's signed-zero behavior.
    if left.is_nan() || left > right {
        left
    } else {
        right
    }
}
fn reflected(index: isize, length: usize) -> usize {
    if length <= 1 {
        return 0;
    }
    let period = 2 * (length - 1) as isize;
    let p = index.rem_euclid(period);
    if p < length as isize {
        p as usize
    } else {
        (period - p) as usize
    }
}
pub fn extract(
    audio: &[f32],
    config: &FeatureConfig,
    blas: &NativeBlas,
    dispatch: &Dispatch,
    check: &dyn Fn() -> Result<()>,
) -> Result<FeatureTensor> {
    config.validate()?;
    validate_hann_size(config)?;
    check()?;
    if config.feature_size == 0 {
        return Err(MathError {
            kind: "ValueError".into(),
            message: "zero-size array to reduction operation maximum which has no identity".into(),
        });
    }
    let length = audio
        .len()
        .checked_add(160)
        .ok_or_else(|| error("Feature dimensions overflow"))?;
    let frames = length
        .checked_add(2 * (config.n_fft / 2))
        .and_then(|padded| padded.checked_sub(config.n_fft))
        .ok_or_else(|| error("Invalid STFT input dimensions"))?
        / config.hop_length;
    if frames == 0 {
        return Err(MathError {
            kind: "ValueError".into(),
            message: "zero-size array to reduction operation maximum which has no identity".into(),
        });
    }
    let bins = rfftfreq_bins(config.n_fft)?;
    let count = bins
        .checked_mul(frames)
        .filter(|n| *n <= isize::MAX as usize / 8)
        .ok_or_else(|| error("STFT allocation too large"))?;
    let window = hann(config)?;
    let filters = mel_filters(config)?;
    let mut buffer = filled(config.n_fft, Complex::new(0.0_f64, 0.0))?;
    let mut spectrum = capacity(count)?;
    let mut planner = FftPlanner::new();
    let fft = planner.plan_fft_forward(config.n_fft);
    for frame in 0..frames {
        if frame % 100 == 0 {
            check()?;
        }
        for (i, value) in buffer.iter_mut().enumerate() {
            let at = reflected(
                (frame * config.hop_length + i) as isize - (config.n_fft / 2) as isize,
                length,
            );
            let sample = audio.get(at).copied().unwrap_or(0.0);
            *value = Complex::new(f64::from(sample * window[i]), 0.0);
        }
        fft.process(&mut buffer);
        spectrum.extend(buffer[..bins].iter().map(|v| [v.re as f32, v.im as f32]));
    }
    let mut powers = complex_absolute(&spectrum, 0, 1, spectrum.len(), dispatch)?;
    for value in &mut powers {
        *value *= *value;
    }
    check()?;
    let mut matrix = blas.mel_product(&filters, &powers, config.feature_size, bins, frames)?;
    check()?;
    for value in &mut matrix {
        *value = numpy_maximum(*value, 1e-10);
    }
    let mut logs = logarithm(&matrix, 0, 1, matrix.len(), dispatch)?;
    let maximum = logs.iter().copied().fold(f32::NEG_INFINITY, numpy_maximum);
    for value in &mut logs {
        *value = (numpy_maximum(*value, maximum - 8.0) + 4.0) / 4.0;
    }
    check()?;
    Ok(FeatureTensor {
        rows: config.feature_size,
        columns: frames,
        values: logs,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn filter_origin_preserves_numpy_negative_zero() {
        let filters = mel_filters(&FeatureConfig::default()).unwrap();
        assert_eq!(filters[0].to_bits(), (-0.0f32).to_bits());
    }
    #[test]
    #[cfg(target_pointer_width = "64")]
    fn rounded_signed_arange_overflow_produces_empty_filters() {
        let signed_limit = (isize::MAX as u128 + 1) as usize;
        // Binary64's spacing below 2^63 is 1024. The midpoint rounds to the
        // even 2^63 endpoint; map both adjacent integer n_fft values per bin.
        let midpoint = signed_limit - 512;
        for stop in [midpoint, midpoint + 1, signed_limit - 1, signed_limit] {
            let n_fft = 2 * (stop - 1) + 1;
            let config = FeatureConfig {
                n_fft,
                ..FeatureConfig::default()
            };
            assert_eq!(rfftfreq_bins(n_fft).unwrap(), 0);
            assert!(mel_filters(&config).unwrap().is_empty());
            assert_eq!(
                hann(&config).unwrap_err().message,
                maximum_size_error().message
            );
        }
        assert_eq!(
            rfftfreq_bins(2 * (midpoint - 2) + 1).unwrap_err().message,
            array_size_error().message
        );
    }
    #[test]
    fn strided_views_validate_allocation_before_access() {
        let dispatch = Dispatch::detect().unwrap();
        assert!(logarithm(&[1.0, 2.0], 0, -1, 2, &dispatch).is_err());
        assert!(complex_absolute(&[[1., 2.]], 0, 1, 2, &dispatch).is_err());
        assert!(
            logarithm(&[], usize::MAX, isize::MAX, 0, &dispatch)
                .unwrap()
                .is_empty()
        );
    }
    #[test]
    fn intermediate_and_output_byte_capacities_fail_without_allocating() {
        let oversized_frequencies = FeatureConfig {
            feature_size: 1usize << (usize::BITS - 4),
            n_fft: 1,
            ..FeatureConfig::default()
        };
        let failure = mel_filters(&oversized_frequencies).unwrap_err();
        assert_eq!(failure.kind, "ValueError");
        assert_eq!(failure.message, array_size_error().message);
        let oversized_window = FeatureConfig {
            feature_size: 0,
            n_fft: usize::MAX,
            ..FeatureConfig::default()
        };
        let failure = hann(&oversized_window).unwrap_err();
        assert_eq!(failure.kind, "ValueError");
        assert_eq!(failure.message, maximum_size_error().message);
        let dispatch = Dispatch::detect().unwrap();
        assert_eq!(
            logarithm(&[1.0], 0, 0, usize::MAX, &dispatch)
                .unwrap_err()
                .kind,
            "ValueError"
        );
        assert_eq!(
            complex_absolute(&[[1.0, 0.0]], 0, 0, usize::MAX, &dispatch)
                .unwrap_err()
                .kind,
            "ValueError"
        );
    }
    #[test]
    fn maximum_retains_nan_payload_and_signed_zero() {
        let payload = f32::from_bits(0xffc00001);
        assert_eq!(numpy_maximum(payload, 1.0).to_bits(), payload.to_bits());
        assert_eq!(numpy_maximum(1.0, payload).to_bits(), payload.to_bits());
        assert_eq!(numpy_maximum(0.0, -0.0).to_bits(), (-0.0_f32).to_bits());
        assert_eq!(numpy_maximum(-0.0, 0.0).to_bits(), 0.0_f32.to_bits());
    }
    #[test]
    fn invalid_dimensions_fail_before_allocation() {
        let config = FeatureConfig {
            feature_size: usize::MAX,
            ..FeatureConfig::default()
        };
        assert!(mel_filters(&config).is_err());
    }
}
