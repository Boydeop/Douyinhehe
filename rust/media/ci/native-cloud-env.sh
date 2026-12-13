# Source this file in the selected Cloud workspace; it does not install or download anything.
# Usage: source rust/media/ci/native-cloud-env.sh /workspace/scratch/opencv-native/install
native_install="${1:-/workspace/scratch/opencv-native/install}"
export CARGO_HOME="${CARGO_HOME:-/workspace/scratch/cargo}"
export RUSTUP_HOME="${RUSTUP_HOME:-/workspace/scratch/rustup}"
export OPENCV_INCLUDE_PATHS="$native_install/include/opencv5"
export OPENCV_LINK_PATHS="$native_install/lib"
export OPENCV_LINK_LIBS=opencv_core,opencv_imgproc,opencv_geometry
export LIBCLANG_PATH="${LIBCLANG_PATH:-/usr/lib/llvm-19/lib}"
export LD_LIBRARY_PATH="$native_install/lib:/workspace/scratch/opencv-dev/usr/lib/x86_64-linux-gnu${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
export PATH="/workspace/Douyinhehe/.venv/bin:/workspace/scratch/opencv-dev/usr/lib/llvm-19/bin:$CARGO_HOME/bin:$PATH"
# miniaudio bindgen in the full desktop product also needs GCC's intrinsic headers.
if [[ -z "${BINDGEN_EXTRA_CLANG_ARGS:-}" ]] && command -v gcc >/dev/null 2>&1; then
    native_gcc_include="$(gcc -print-file-name=include)"
    if [[ -d "$native_gcc_include" ]]; then
        export BINDGEN_EXTRA_CLANG_ARGS="-I$native_gcc_include"
    fi
    unset native_gcc_include
fi
unset native_install
