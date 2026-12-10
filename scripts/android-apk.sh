#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

export ANDROID_HOME="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-/opt/android-sdk}}"
BUILD_TOOLS="${ANDROID_BUILD_TOOLS:-$(ls -d "$ANDROID_HOME"/build-tools/* 2>/dev/null | sort -V | tail -n 1)}"
ZIPALIGN="$BUILD_TOOLS/zipalign"
APKSIGNER="$BUILD_TOOLS/apksigner"

SKIP_BUILD=0
if [[ "${1:-}" == "--skip-build" ]]; then
  SKIP_BUILD=1
fi

if [[ "$SKIP_BUILD" != "1" ]]; then
  bash "$ROOT_DIR/scripts/android-build.sh"
fi

VERSION="0.0.1"
if [[ -f "$ROOT_DIR/VERSION" ]]; then
  VERSION="$(tr -d ' \r\n' < "$ROOT_DIR/VERSION")"
fi

DIST_DIR="$ROOT_DIR/dist/android"
mkdir -p "$DIST_DIR"

KEYSTORE="$DIST_DIR/debug.keystore"
if [[ ! -f "$KEYSTORE" ]]; then
  echo "==> Creating persistent debug keystore at $KEYSTORE"
  keytool -genkeypair -v \
    -keystore "$KEYSTORE" \
    -storepass android \
    -alias androiddebugkey \
    -keypass android \
    -keyalg RSA \
    -keysize 2048 \
    -validity 10000 \
    -dname "CN=Android Debug,O=Android,C=US"
fi

RAW_APK="$(find "$ROOT_DIR/src-tauri/gen/android/app/build/outputs/apk/arm64" -type f -name '*.apk' ! -name '*androidTest*' 2>/dev/null | sort | head -n 1 || true)"
if [[ -z "$RAW_APK" ]]; then
  RAW_APK="$(find "$ROOT_DIR/src-tauri/gen/android/app/build/outputs/apk" -type f -name '*.apk' ! -name '*androidTest*' 2>/dev/null | sort | head -n 1 || true)"
fi

if [[ -z "$RAW_APK" || ! -f "$RAW_APK" ]]; then
  echo "Error: Built arm64 APK not found under src-tauri/gen/android/app/build/outputs/apk/" >&2
  exit 1
fi

echo "==> Found built APK: $RAW_APK"
ALIGNED_APK="$DIST_DIR/RapidRAW-${VERSION}-arm64-v8a-aligned.apk"
FINAL_APK="$DIST_DIR/RapidRAW-${VERSION}-arm64-v8a.apk"

"$ZIPALIGN" -f -P 16 4 "$RAW_APK" "$ALIGNED_APK"
"$APKSIGNER" sign \
  --ks "$KEYSTORE" \
  --ks-pass pass:android \
  --ks-key-alias androiddebugkey \
  --key-pass pass:android \
  --out "$FINAL_APK" \
  "$ALIGNED_APK"
rm -f "$ALIGNED_APK" "${FINAL_APK}.idsig"

echo "==> Packaged APK: $FINAL_APK ($(du -h "$FINAL_APK" | awk '{print $1}'))"
echo "==> Running Android 16/17 preflight verification..."
bash "$ROOT_DIR/scripts/android-preflight.sh" "$FINAL_APK" "$ROOT_DIR"
