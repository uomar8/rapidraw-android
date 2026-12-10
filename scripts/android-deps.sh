#!/usr/bin/env bash
# Idempotent Android 16/17 (arm64-v8a, 16KB-aligned) native dependency builder for RapidRAW.
# Cross-compiles lean FFmpeg n9.0.2 + static LGPL codecs + verifies ONNX Runtime v1.24.4.
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

ANDROID_HOME="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-/opt/android-sdk}}"
if [[ -z "${ANDROID_NDK_HOME:-}" ]]; then
  ANDROID_NDK_HOME="$(ls -d "$ANDROID_HOME"/ndk/* 2>/dev/null | sort -V | tail -n 1)"
fi
API_LEVEL="${ANDROID_API_LEVEL:-36}"
TOOLCHAIN="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64"
TARGET_TRIPLE="aarch64-linux-android${API_LEVEL}"

export CC="$TOOLCHAIN/bin/${TARGET_TRIPLE}-clang"
export CXX="$TOOLCHAIN/bin/${TARGET_TRIPLE}-clang++"
export AR="$TOOLCHAIN/bin/llvm-ar"
export RANLIB="$TOOLCHAIN/bin/llvm-ranlib"
export STRIP="$TOOLCHAIN/bin/llvm-strip"
export NM="$TOOLCHAIN/bin/llvm-nm"
export READELF="$TOOLCHAIN/bin/llvm-readelf"

JOBS="$(nproc 2>/dev/null || echo 4)"
DEPS_WORK="$ROOT_DIR/build/android-deps"
SRC_DIR="$DEPS_WORK/src"
SYSROOT_DIR="$DEPS_WORK/sysroot"
FFMPEG_PREFIX="$DEPS_WORK/ffmpeg-install"
ORT_DIR="$ROOT_DIR/src-tauri/libs/arm64-v8a"
ORT_FFMPEG_DIR="$ORT_DIR/ffmpeg"
JNILIBS_DIR="$ROOT_DIR/src-tauri/gen/android/app/src/main/jniLibs/arm64-v8a"

mkdir -p "$SRC_DIR" "$SYSROOT_DIR/lib/pkgconfig" "$SYSROOT_DIR/include" "$FFMPEG_PREFIX" "$ORT_FFMPEG_DIR" "$JNILIBS_DIR"

# 1. Verify / fetch ONNX Runtime v1.24.4 for Android arm64-v8a
ORT_SHA256="7f2f5c400f70a70bc4dce907752c48e2691de5e70d4c08cff45639e0e98f480e"
ORT_URL="https://huggingface.co/CyberTimon/RapidRAW-Models/resolve/main/onnxruntimes-v1.24.4/libonnxruntime-android-arm64-v8a.so?download=true"
ORT_SO="$ORT_DIR/libonnxruntime.so"

if [[ ! -f "$ORT_SO" ]] || [[ "$(sha256sum "$ORT_SO" | awk '{print $1}')" != "$ORT_SHA256" ]]; then
  echo "==> Downloading libonnxruntime.so (v1.24.4 arm64-v8a)"
  curl -fsSL -o "${ORT_SO}.tmp" "$ORT_URL"
  GOT_SHA="$(sha256sum "${ORT_SO}.tmp" | awk '{print $1}')"
  if [[ "$GOT_SHA" != "$ORT_SHA256" ]]; then
    echo "ERROR: libonnxruntime.so SHA-256 mismatch ($GOT_SHA != $ORT_SHA256)" >&2
    rm -f "${ORT_SO}.tmp"
    exit 1
  fi
  mv "${ORT_SO}.tmp" "$ORT_SO"
fi
cp -f "$ORT_SO" "$JNILIBS_DIR/libonnxruntime.so"

# Fast-path check if all 6 FFmpeg libs are already staged and valid
FFMPEG_STAMP="$ORT_FFMPEG_DIR/.stamp-android-${API_LEVEL}-946fcce0"
ALL_FFMPEG_LIBS=(libavutil.so libswresample.so libswscale.so libavcodec.so libavformat.so libavfilter.so)
FFMPEG_PRESENT=true
for lib in "${ALL_FFMPEG_LIBS[@]}"; do
  if [[ ! -f "$ORT_FFMPEG_DIR/$lib" ]] || [[ ! -f "$JNILIBS_DIR/$lib" ]]; then
    FFMPEG_PRESENT=false
    break
  fi
done
if [[ "$FFMPEG_PRESENT" == true && -f "$FFMPEG_STAMP" ]]; then
  echo "==> Android FFmpeg libraries already built and staged ($FFMPEG_STAMP). Skipping build."
  exit 0
fi

fetch_repo() {
  local url="$1" tag="$2" dest="$3"
  if [[ ! -d "$dest/.git" ]]; then
    echo "==> Cloning $url ($tag)"
    git -c advice.detachedHead=false clone --quiet --depth 1 --branch "$tag" "$url" "$dest"
  fi
}

# Create shared Meson cross file for aarch64-linux-android
MESON_CROSS="$DEPS_WORK/meson-android-arm64.ini"
cat > "$MESON_CROSS" <<EOF
[binaries]
c = '$CC'
cpp = '$CXX'
ar = '$AR'
strip = '$STRIP'
pkg-config = 'pkg-config'

[built-in options]
c_args = ['-O2', '-fPIC']
cpp_args = ['-O2', '-fPIC']
c_link_args = ['-Wl,-z,max-page-size=16384']
cpp_link_args = ['-Wl,-z,max-page-size=16384']

[host_machine]
system = 'android'
cpu_family = 'aarch64'
cpu = 'aarch64'
endian = 'little'
EOF

export PKG_CONFIG_PATH="$SYSROOT_DIR/lib/pkgconfig"
export PKG_CONFIG_LIBDIR="$SYSROOT_DIR/lib/pkgconfig"

# 2. Static libopus (v1.6.1)
if [[ ! -f "$SYSROOT_DIR/lib/libopus.a" ]]; then
  echo "==> Building static libopus v1.6.1"
  fetch_repo "https://github.com/xiph/opus.git" "v1.6.1" "$SRC_DIR/opus"
  cmake -S "$SRC_DIR/opus" -B "$DEPS_WORK/build-opus" -G Ninja \
    -DCMAKE_BUILD_TYPE=Release \
    -DCMAKE_SYSTEM_NAME=Android \
    -DCMAKE_SYSTEM_VERSION="$API_LEVEL" \
    -DCMAKE_ANDROID_ARCH_ABI=arm64-v8a \
    -DCMAKE_ANDROID_NDK="$ANDROID_NDK_HOME" \
    -DCMAKE_C_FLAGS="-O2 -fPIC" \
    -DCMAKE_INSTALL_PREFIX="$SYSROOT_DIR" \
    -DCMAKE_INSTALL_LIBDIR=lib \
    -DBUILD_SHARED_LIBS=OFF \
    -DOPUS_BUILD_PROGRAMS=OFF \
    -DOPUS_BUILD_TESTING=OFF
  cmake --build "$DEPS_WORK/build-opus" --target install -j"$JOBS"
fi

# 3. Static libdav1d (1.5.5)
if [[ ! -f "$SYSROOT_DIR/lib/libdav1d.a" ]]; then
  echo "==> Building static libdav1d 1.5.5"
  fetch_repo "https://code.videolan.org/videolan/dav1d.git" "1.5.5" "$SRC_DIR/dav1d"
  rm -rf "$DEPS_WORK/build-dav1d"
  meson setup "$DEPS_WORK/build-dav1d" "$SRC_DIR/dav1d" \
    --cross-file="$MESON_CROSS" \
    --prefix="$SYSROOT_DIR" \
    --libdir=lib \
    --buildtype=release \
    --default-library=static \
    -Denable_tools=false \
    -Denable_tests=false
  ninja -C "$DEPS_WORK/build-dav1d" install
fi

# 4. Static libopenh264 (v2.6.0)
if [[ ! -f "$SYSROOT_DIR/lib/libopenh264.a" ]]; then
  echo "==> Building static libopenh264 v2.6.0"
  fetch_repo "https://github.com/cisco/openh264.git" "v2.6.0" "$SRC_DIR/openh264"
  rm -rf "$DEPS_WORK/build-openh264"
  meson setup "$DEPS_WORK/build-openh264" "$SRC_DIR/openh264" \
    --cross-file="$MESON_CROSS" \
    --prefix="$SYSROOT_DIR" \
    --libdir=lib \
    --buildtype=release \
    --default-library=static \
    -Dtests=disabled
  ninja -C "$DEPS_WORK/build-openh264" install
fi

# 5. Static libvpx (v1.17.0)
if [[ ! -f "$SYSROOT_DIR/lib/libvpx.a" ]]; then
  echo "==> Building static libvpx v1.17.0"
  fetch_repo "https://chromium.googlesource.com/webm/libvpx" "v1.17.0" "$SRC_DIR/libvpx"
  rm -rf "$DEPS_WORK/build-vpx"
  mkdir -p "$DEPS_WORK/build-vpx"
  (
    cd "$DEPS_WORK/build-vpx"
    CROSS="${TOOLCHAIN}/bin/llvm-" \
    AS="$CC" \
    LD="$CC" \
    "$SRC_DIR/libvpx/configure" \
      --prefix="$SYSROOT_DIR" \
      --target=arm64-android-gcc \
      --enable-static \
      --disable-shared \
      --enable-pic \
      --enable-vp9-highbitdepth \
      --disable-examples \
      --disable-tools \
      --disable-docs \
      --disable-unit-tests \
      --extra-cflags="-O2 -fPIC" \
      --extra-cxxflags="-O2 -fPIC"
    make -j"$JOBS" install
  )
fi

# 6. Cross-compile FFmpeg n9.0.2 (commit 946fcce07b6dcd0331c8cc609192aeff5e1924f8)
echo "==> Building lean FFmpeg n9.0.2 (Android arm64-v8a, 16KB-aligned, unversioned SONAMEs)"
fetch_repo "https://github.com/FFmpeg/FFmpeg.git" "n9.0.2" "$SRC_DIR/ffmpeg"
FFMPEG_COMMIT="$(git -C "$SRC_DIR/ffmpeg" rev-parse HEAD)"
if [[ "$FFMPEG_COMMIT" != "946fcce07b6dcd0331c8cc609192aeff5e1924f8" ]]; then
  echo "ERROR: FFmpeg n9.0.2 commit mismatch ($FFMPEG_COMMIT)" >&2
  exit 1
fi

source "$ROOT_DIR/src-tauri/scripts/ffmpeg/lean.sh"
lean_configure android zlib libdav1d libopus libopenh264 libvpx

if [[ "${REBUILD_FFMPEG:-0}" == "1" ]] || [[ ! -f "$FFMPEG_PREFIX/lib/libavfilter.so" ]] || [[ ! -f "$FFMPEG_PREFIX/lib/libavformat.so" ]]; then
  rm -rf "$DEPS_WORK/build-ffmpeg"
  mkdir -p "$DEPS_WORK/build-ffmpeg"
  (
    cd "$DEPS_WORK/build-ffmpeg"
    if ! "$SRC_DIR/ffmpeg/configure" \
      --prefix="$FFMPEG_PREFIX" \
      --enable-cross-compile \
      --arch=aarch64 \
      --cpu=armv8-a \
      --target-os=android \
      --cc="$CC" \
      --cxx="$CXX" \
      --ar="$AR" \
      --ranlib="$RANLIB" \
      --strip="$STRIP" \
      --nm="$NM" \
      --enable-neon \
      --disable-symver \
      "${LEAN_FLAGS[@]}" \
      --pkg-config=pkg-config \
      --pkg-config-flags=--static \
      --extra-cflags="-O2 -fPIC -I$SYSROOT_DIR/include" \
      --extra-cxxflags="-O2 -fPIC -I$SYSROOT_DIR/include" \
      --extra-ldflags="-Wl,-z,max-page-size=16384 -L$SYSROOT_DIR/lib" \
      --extra-libs="-lm -lc++_static -lc++abi -landroid -lmediandk" \
      > configure.log 2>&1; then
      cat configure.log
      tail -n 60 ffbuild/config.log
      exit 1
    fi

    lean_verify . configure.log

    # Enforce unversioned SONAMEs so DT_NEEDED uses lib<name>.so (required by Android bionic linker)
    sed -i 's/^SLIBNAME_WITH_MAJOR=.*/SLIBNAME_WITH_MAJOR=$(SLIBNAME)/' ffbuild/config.mak
    sed -i 's/^SLIB_INSTALL_NAME=.*/SLIB_INSTALL_NAME=$(SLIBNAME)/' ffbuild/config.mak
    sed -i 's/^SLIB_INSTALL_LINKS=.*/SLIB_INSTALL_LINKS=/' ffbuild/config.mak
    sed -i 's/^SHFLAGS=.*/SHFLAGS=-shared -Wl,-soname,$(SLIBNAME) -Wl,-Bsymbolic -Wl,-z,max-page-size=16384/' ffbuild/config.mak

    make -j"$JOBS"
    make install
  )
fi

echo "==> Staging and verifying 16KB ELF alignment for FFmpeg shared libraries"
for lib in "${ALL_FFMPEG_LIBS[@]}"; do
  src_so="$FFMPEG_PREFIX/lib/$lib"
  if [[ ! -f "$src_so" ]]; then
    echo "ERROR: Missing expected FFmpeg library $src_so" >&2
    exit 1
  fi
  cp -fL "$src_so" "$ORT_FFMPEG_DIR/$lib"
  chmod 0755 "$ORT_FFMPEG_DIR/$lib"
  "$STRIP" --strip-unneeded "$ORT_FFMPEG_DIR/$lib"
  cp -f "$ORT_FFMPEG_DIR/$lib" "$JNILIBS_DIR/$lib"

  # Verify 16KB alignment, zero TEXTREL, zero versioned DT_NEEDED
  bad_load="$("$READELF" -l "$JNILIBS_DIR/$lib" | awk '/LOAD/ {align=$NF; if (strtonum(align) < 16384) print $0}')"
  if [[ -n "$bad_load" ]]; then
    echo "ERROR: $lib failed 16KB LOAD alignment: $bad_load" >&2
    exit 1
  fi
  if "$READELF" -d "$JNILIBS_DIR/$lib" | grep -q "TEXTREL"; then
    echo "ERROR: $lib contains DT_TEXTREL" >&2
    exit 1
  fi
  bad_dep="$("$READELF" -d "$JNILIBS_DIR/$lib" | sed -n 's/.*Shared library: \[\(.*\)\].*/\1/p' | grep -E '\.so\.[0-9]' || true)"
  if [[ -n "$bad_dep" ]]; then
    echo "ERROR: $lib has versioned DT_NEEDED: $bad_dep" >&2
    exit 1
  fi
done

# Verify major ABI symbols exist (avutil:61, avcodec:63, avformat:63, avfilter:12)
all_syms="$("$NM" -D --defined-only "$JNILIBS_DIR"/lib*.so | awk '{print $NF}')"
for sym in avutil_version avcodec_version avformat_version avfilter_version av_jni_set_java_vm; do
  if ! grep -Fxq "$sym" <<< "$all_syms"; then
    echo "ERROR: Missing expected FFmpeg symbol $sym" >&2
    exit 1
  fi
done

touch "$FFMPEG_STAMP"
ls -lh "$JNILIBS_DIR"/lib*.so
echo "==> android-deps.sh completed successfully!"
