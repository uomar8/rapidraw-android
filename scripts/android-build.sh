#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

export ANDROID_HOME="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-/opt/android-sdk}}"
export ANDROID_SDK_ROOT="$ANDROID_HOME"

if [[ -z "${NDK_HOME:-${ANDROID_NDK_HOME:-}}" ]]; then
  NDK_HOME="$(ls -d "$ANDROID_HOME"/ndk/* 2>/dev/null | sort -V | tail -n 1 || true)"
fi
export NDK_HOME="${NDK_HOME:-$ANDROID_NDK_HOME}"
export ANDROID_NDK_HOME="$NDK_HOME"

if [[ ! -d "$NDK_HOME" ]]; then
  echo "Error: Android NDK not found under $ANDROID_HOME/ndk" >&2
  exit 1
fi

TOOLCHAIN="$NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin"
API="${ANDROID_API:-36}"
if [[ ! -x "$TOOLCHAIN/aarch64-linux-android${API}-clang" ]]; then
  API="$(ls "$TOOLCHAIN"/aarch64-linux-android*-clang 2>/dev/null | sed -E 's/.*aarch64-linux-android([0-9]+)-clang/\1/' | sort -n | tail -n 1)"
fi

export CC_aarch64_linux_android="$TOOLCHAIN/aarch64-linux-android${API}-clang"
export CXX_aarch64_linux_android="$TOOLCHAIN/aarch64-linux-android${API}-clang++"
export AR_aarch64_linux_android="$TOOLCHAIN/llvm-ar"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$TOOLCHAIN/aarch64-linux-android${API}-clang"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS="${CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS:--C link-arg=-Wl,-z,max-page-size=16384 -C link-arg=-Wl,-z,common-page-size=16384}"
export ORT_SKIP_DOWNLOAD=1
export ORT_LIB_PATH="$ROOT_DIR/src-tauri/libs/arm64-v8a"
export PKG_CONFIG_ALLOW_CROSS=1

if [[ -z "${JAVA_HOME:-}" ]]; then
  JAVA_BIN="$(command -v java || true)"
  if [[ -n "$JAVA_BIN" ]]; then
    JAVA_HOME="$(dirname "$(dirname "$(readlink -f "$JAVA_BIN")")")"
    export JAVA_HOME
  fi
fi

echo "==> Staging Android dependencies (FFmpeg + ONNX Runtime)"
bash "$ROOT_DIR/scripts/android-deps.sh"

if [[ ! -d "$ROOT_DIR/node_modules" ]]; then
  echo "==> Installing npm dependencies"
  npm ci
fi

if [[ ! -f "$ROOT_DIR/dist/index.html" ]]; then
  echo "==> Building frontend bundle"
  npm run build
fi

TAURI_ARGS=(--apk --split-per-abi --target aarch64 --ci)
if [[ "${RAPIDRAW_ANDROID_DEBUG:-0}" == "1" ]]; then
  TAURI_ARGS+=(--debug)
fi

echo "==> Building Tauri Android APK (target=aarch64, API=${API})"
npx tauri android build "${TAURI_ARGS[@]}"

SO_PATH="$ROOT_DIR/src-tauri/gen/android/app/src/main/jniLibs/arm64-v8a/librapidraw_lib.so"
if [[ ! -f "$SO_PATH" ]]; then
  echo "Error: $SO_PATH not produced by Tauri build" >&2
  exit 1
fi

echo "==> Verifying JNI exports in librapidraw_lib.so"
NM="$TOOLCHAIN/llvm-nm"
EXPORTS="$("$NM" -D --defined-only "$SO_PATH" | awk '{print $NF}')"
for sym in \
  Java_io_github_CyberTimon_RapidRAW_MainActivity_nativeInitObservability \
  Java_io_github_CyberTimon_RapidRAW_MainActivity_nativeOnSurfaceCreated \
  Java_io_github_CyberTimon_RapidRAW_MainActivity_nativeOnSurfaceChanged \
  Java_io_github_CyberTimon_RapidRAW_MainActivity_nativeOnSurfaceDestroyed; do
  if ! grep -Fxq "$sym" <<<"$EXPORTS"; then
    echo "Error: missing expected JNI export $sym in $SO_PATH" >&2
    exit 1
  fi
done
echo "==> android-build.sh completed successfully!"
