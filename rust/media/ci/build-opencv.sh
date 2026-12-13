#!/usr/bin/env bash
# Reproduce the native engine used by the unchanged Python OpenCV 5.1.0.95 wheel.
set -euo pipefail
native_root="${1:?usage: build-opencv.sh NATIVE_ROOT}"
mkdir -p "$native_root"
native_root="$(cd "$native_root" && pwd)"
install="$native_root/install"
if [[ -x "$install/bin/opencv_version" ]] && [[ "$($install/bin/opencv_version)" == "5.1.0" ]] && [[ -f "$install/lib/libopencv_geometry.so.5.1.0" ]]; then
    echo "Using cached native OpenCV 5.1.0: $install"
    exit 0
fi
archive="$native_root/opencv-5.1.0.tar.gz"
source_url="https://github.com/opencv/opencv/archive/refs/tags/5.1.0.tar.gz"
source_sha="638c1dae7e37e45afea21aa217dc667ad7cf57acc66cdf652c074f1e0e5ad6d2"
if [[ ! -f "$archive" ]]; then
    curl --fail --location --retry 3 --silent --show-error "$source_url" --output "$archive"
fi
printf '%s  %s\n' "$source_sha" "$archive" | sha256sum --check --status
if [[ ! -d "$native_root/opencv-5.1.0" ]]; then
    tar -xzf "$archive" -C "$native_root"
fi
cmake -S "$native_root/opencv-5.1.0" -B "$native_root/build" \
    -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX="$install" \
    -DBUILD_LIST=core,imgproc,geometry -DBUILD_SHARED_LIBS=ON \
    -DBUILD_TESTS=OFF -DBUILD_PERF_TESTS=OFF -DBUILD_EXAMPLES=OFF \
    -DBUILD_opencv_python3=OFF -DBUILD_opencv_python2=OFF \
    -DWITH_IPP=ON -DWITH_OPENCL=ON -DWITH_TBB=OFF \
    -DWITH_FFMPEG=OFF -DWITH_V4L=OFF -DWITH_GTK=OFF -DWITH_QT=OFF \
    -DCPU_BASELINE=SSE3 \
    -DCPU_DISPATCH=SSE4_1,SSE4_2,AVX,FP16,AVX2,AVX_VNNI,AVX512_SKX,AVX512_CLX
cmake --build "$native_root/build" --parallel "${DOUYIN_NATIVE_BUILD_JOBS:-2}"
cmake --install "$native_root/build"
"$install/bin/opencv_version" --verbose > "$native_root/OPENCV_BUILDINFO.txt"
sha256sum "$install"/lib/libopencv_*.so.5.1.0 > "$native_root/OPENCV_SHA256SUMS.txt"
