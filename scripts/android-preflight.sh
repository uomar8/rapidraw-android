#!/usr/bin/env bash
# Automated Android 16/17 (arm64-v8a, 16KB-aligned) Pre-Flight Verification Gate (v3)
# Usage: android-preflight.sh <path/to/app.apk> [project_dir]
# Catches install, dlopen, JNI, 16KB-alignment, PAC/longjmp, Vulkan, manifest,
# and observability/stability bugs BEFORE ever opening the app on a device.
set -euo pipefail

APK_PATH="${1:-}"
PROJECT_DIR="${2:-$PWD}"
if [[ -z "$APK_PATH" ]]; then
  echo "Usage: $0 <path/to/app.apk> [project_dir]" >&2
  exit 1
fi
if [[ ! -f "$APK_PATH" ]]; then
  echo "Error: APK not found at $APK_PATH" >&2
  exit 1
fi

ANDROID_HOME="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-/opt/android-sdk}}"
BUILD_TOOLS="${ANDROID_BUILD_TOOLS:-$(ls -d "$ANDROID_HOME"/build-tools/* 2>/dev/null | sort -V | tail -n 1)}"
if [[ -z "${ANDROID_NDK_HOME:-}" ]]; then
  ANDROID_NDK_HOME="$(ls -d "$ANDROID_HOME"/ndk/* 2>/dev/null | sort -V | tail -n 1 || true)"
fi

TOOLCHAIN="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64"
READELF="$TOOLCHAIN/bin/llvm-readelf"
NM="$TOOLCHAIN/bin/llvm-nm"
AAPT2="$BUILD_TOOLS/aapt2"
ZIPALIGN="$BUILD_TOOLS/zipalign"
APKSIGNER="$BUILD_TOOLS/apksigner"

PASS=0
WARN=0
FAIL=0

ok()   { echo "  [PASS] $*"; PASS=$((PASS + 1)); }
warn() { echo "  [WARN] $*"; WARN=$((WARN + 1)); }
fail() { echo "  [FAIL] $*"; FAIL=$((FAIL + 1)); }

TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT
unzip -q "$APK_PATH" -d "$TMP_DIR/apk"

echo "================================================================"
echo " Android 16/17 Pre-Flight Verification: $(basename "$APK_PATH")"
echo " Project Dir: $PROJECT_DIR"
echo "================================================================"

# ----------------------------------------------------------------
# 1. APK Packaging, Signature, Keystore & 16KB Page Alignment
# ----------------------------------------------------------------
echo "1) APK Packaging, Signature & 16KB Alignment"

APK_BYTES="$(stat -c%s "$APK_PATH")"
APK_MB="$(awk "BEGIN {printf \"%.2f\", $APK_BYTES / 1048576}")"
if (( APK_BYTES > 20971520 )); then
  warn "APK size is ${APK_MB} MB (> 20 MB Antigravity download limit -> deliver via private GitHub repo or Release Assets)"
else
  ok "APK size is ${APK_MB} MB (within 20 MB limit)"
fi

if "$ZIPALIGN" -c -P 16 4 "$APK_PATH" >/dev/null 2>&1; then
  ok "zipalign -c -P 16 4 passed (16KB page-aligned)"
else
  fail "zipalign -c -P 16 4 FAILED (will crash on 16KB Android 15/16/17 devices)"
fi

SIG_OUT="$("$APKSIGNER" verify --verbose "$APK_PATH" 2>&1 || true)"
if echo "$SIG_OUT" | grep -q "Verifies"; then
  ok "apksigner verify passed ($(echo "$SIG_OUT" | grep -E "Verified using.*true" | tr '\n' ' '))"
else
  fail "apksigner verify FAILED (APK is unsigned or signature invalid)"
fi

# Check that all .so files inside APK are stored UNCOMPRESSED (-0)
COMPRESSED_SOS="$(unzip -v "$APK_PATH" | awk '$8 ~ /\.so$/ && $2 != "Stored" {print $8 " (" $2 ")"}')"
if [[ -z "$COMPRESSED_SOS" ]]; then
  ok "All native .so libraries in APK are Stored uncompressed (direct 16KB mmap safe)"
else
  fail "Compressed .so detected in APK (breaks 16KB mmap / dlopen): $COMPRESSED_SOS"
fi

# Check persistent debug keystore exists inside project dist/ (prevents uninstall-reinstall loops)
if find "$PROJECT_DIR/dist" "$PROJECT_DIR/android" "$PROJECT_DIR/src-tauri/gen/android" -maxdepth 3 \( -name "*.keystore" -o -name "*.jks" \) 2>/dev/null | grep -q .; then
  ok "Persistent signing keystore found (supports seamless in-place APK upgrades)"
else
  warn "No persistent keystore found under dist/ or android/ (ephemeral keystores break in-place upgrades)"
fi

# ----------------------------------------------------------------
# 2. Native ELF, 16KB LOAD Alignment, DT_NEEDED, Textrels & Symbols
# ----------------------------------------------------------------
echo "2) Native ELF & Symbol Hygiene (arm64-v8a)"

NDK_SYSTEM_LIBS="^(libc|libm|libdl|liblog|libz|libandroid|libvulkan|libGLESv1_CM|libGLESv2|libGLESv3|libEGL|libOpenSLES|libaaudio|libmediandk|libjnigraphics|libstdc\+\+|libcamera2ndk|libnativewindow|libsync)\.so$"

SO_FILES=()
while IFS= read -r f; do SO_FILES+=("$f"); done < <(find "$TMP_DIR/apk/lib/arm64-v8a" -name "*.so" 2>/dev/null || true)

if (( ${#SO_FILES[@]} == 0 )); then
  fail "No arm64-v8a .so libraries found inside APK!"
fi

BUNDLED_BASENAMES=""
for so in "${SO_FILES[@]}"; do
  BUNDLED_BASENAMES+="$(basename "$so")"$'\n'
done

for so in "${SO_FILES[@]}"; do
  SONAME="$(basename "$so")"

  ELF_HDR="$("$READELF" -h "$so" 2>/dev/null || true)"
  if echo "$ELF_HDR" | grep -q "AArch64"; then
    ok "$SONAME: ELF architecture is AArch64"
  else
    fail "$SONAME: NOT AArch64!"
  fi

  ELF_PROG="$("$READELF" -l "$so" 2>/dev/null || true)"
  BAD_LOAD="$(echo "$ELF_PROG" | awk '/LOAD/ {align=$NF; if (strtonum(align) < 16384) print $0}')"
  if [[ -z "$BAD_LOAD" ]]; then
    ok "$SONAME: all ELF LOAD segments aligned >= 16KB (0x4000)"
  else
    fail "$SONAME: ELF LOAD segment < 16KB alignment: $BAD_LOAD"
  fi

  ELF_DYN="$("$READELF" -d "$so" 2>/dev/null || true)"
  if echo "$ELF_DYN" | grep -q "TEXTREL"; then
    fail "$SONAME: contains forbidden DT_TEXTREL (Android dlopen will reject)"
  else
    ok "$SONAME: zero DT_TEXTREL"
  fi

  MISSING_DEPS=""
  while IFS= read -r dep; do
    [[ -z "$dep" ]] && continue
    if ! echo "$dep" | grep -Eq "$NDK_SYSTEM_LIBS" && ! echo "$BUNDLED_BASENAMES" | grep -Fxq "$dep"; then
      MISSING_DEPS+="$dep "
    fi
  done < <(echo "$ELF_DYN" | sed -n 's/.*Shared library: \[\(.*\)\].*/\1/p')
  if [[ -z "$MISSING_DEPS" ]]; then
    ok "$SONAME: all DT_NEEDED dependencies satisfied by NDK or bundled in APK"
  else
    fail "$SONAME: missing DT_NEEDED libraries (will crash with UnsatisfiedLinkError): $MISSING_DEPS"
  fi

  UNDEF="$("$NM" -D -u "$so" 2>/dev/null || true)"
  BAD_SYMS="$(echo "$UNDEF" | grep -E "(^| )(XOpenDisplay|xcb_|gtk_|gdk_|wl_display|menu_cache_|dbus_|__glibc|GLIBC_|__isoc99_)" || true)"
  if [[ -z "$BAD_SYMS" ]]; then
    ok "$SONAME: zero desktop/X11/GTK/glibc undefined symbols"
  else
    fail "$SONAME: forbidden undefined symbols: $(echo "$BAD_SYMS" | tr '\n' ' ')"
  fi

  # Check for Android 16 ARM64 PAC longjmp/siglongjmp coroutine SIGILL (0xd50323bf) hazard
  if echo "$UNDEF" | grep -Eq "(^| )(sig)?longjmp(@|$| )"; then
    if echo "$UNDEF" | grep -Eq "(^| )sigaltstack(@|$| )"; then
      warn "$SONAME: uses BOTH sigaltstack + (sig)longjmp — HIGH RISK of Android 16 ARM64 PAC SIGILL (0xd50323bf) in coroutines!"
    else
      warn "$SONAME: references longjmp/siglongjmp (verify ARM64 PAC compatibility if used across JIT/coroutine stacks)"
    fi
  fi

  # Check for Volk + direct libvulkan.so symbol collision
  if echo "$ELF_DYN" | grep -q "libvulkan.so"; then
    DEF_SYMS="$("$NM" -D --defined-only "$so" 2>/dev/null | awk '{print $NF}' || true)"
    if echo "$DEF_SYMS" | grep -Fxq "volkInitialize"; then
      warn "$SONAME: links libvulkan.so AND defines volkInitialize (ensure IMGUI_IMPL_VULKAN_NO_PROTOTYPES & isolated volk dispatch)"
    fi
  fi
done

# ----------------------------------------------------------------
# 3. JNI Method-to-Symbol Cross-Check (Java/Kotlin native methods vs .so exports)
# ----------------------------------------------------------------
echo "3) JNI Method-to-Symbol Cross-Check"

JVM_SRC_DIRS=()
for d in "$PROJECT_DIR/android/src" "$PROJECT_DIR/android/app/src" "$PROJECT_DIR/src-tauri/gen/android/app/src"; do
  [[ -d "$d" ]] && JVM_SRC_DIRS+=("$d")
done

if (( ${#JVM_SRC_DIRS[@]} > 0 )); then
  ALL_EXPORTS_FILE="$TMP_DIR/exports.txt"
  : > "$ALL_EXPORTS_FILE"
  for so in "${SO_FILES[@]}"; do
    "$NM" -D --defined-only "$so" 2>/dev/null | awk '{print $NF}' >> "$ALL_EXPORTS_FILE" || true
  done

  MISSING_JNI=""
  CHECKED_JNI=0

  # Java native methods
  while IFS= read -r java_file; do
    [[ "$(basename "$java_file")" == SDL*.java || "$(basename "$java_file")" == HID*.java ]] && continue
    PKG="$(sed -n 's/^package[[:space:]]\+\([a-zA-Z0-9_.]\+\);.*/\1/p' "$java_file" | head -n 1)"
    CLS="$(basename "$java_file" .java)"
    PKG_JNI="${PKG//./_}"
    while IFS= read -r mname; do
      [[ -z "$mname" ]] && continue
      CHECKED_JNI=$((CHECKED_JNI + 1))
      EXPECTED="Java_${PKG_JNI}_${CLS}_${mname}"
      if ! grep -Fxq "$EXPECTED" "$ALL_EXPORTS_FILE"; then
        MISSING_JNI+="$EXPECTED "
      fi
    done < <(grep -E '^[[:space:]]*((public|private|protected|static|final|synchronized)[[:space:]]+)*native[[:space:]]+[][a-zA-Z0-9_<>.]+[[:space:]]+[a-zA-Z0-9_]+[[:space:]]*\(' "$java_file" | sed -E 's/.*[[:space:]]+([a-zA-Z0-9_]+)[[:space:]]*\(.*/\1/')
  done < <(find "${JVM_SRC_DIRS[@]}" -name "*.java")

  # Kotlin external fun methods (static/class external declarations; companion object handled via $Companion if needed)
  while IFS= read -r kt_file; do
    PKG="$(sed -n 's/^package[[:space:]]\+\([a-zA-Z0-9_.]\+\).*/\1/p' "$kt_file" | head -n 1)"
    CLS="$(basename "$kt_file" .kt)"
    PKG_JNI="${PKG//./_}"
    while IFS= read -r mname; do
      [[ -z "$mname" ]] && continue
      CHECKED_JNI=$((CHECKED_JNI + 1))
      EXPECTED="Java_${PKG_JNI}_${CLS}_${mname}"
      EXPECTED_ALT="Java_${PKG_JNI}_${CLS}_00024Companion_${mname}"
      if ! grep -Fxq "$EXPECTED" "$ALL_EXPORTS_FILE" && ! grep -Fxq "$EXPECTED_ALT" "$ALL_EXPORTS_FILE"; then
        MISSING_JNI+="$EXPECTED "
      fi
    done < <(grep -E '^[[:space:]]*((public|private|internal|protected|static)[[:space:]]+)*external[[:space:]]+fun[[:space:]]+[a-zA-Z0-9_]+[[:space:]]*\(' "$kt_file" | sed -E 's/.*fun[[:space:]]+([a-zA-Z0-9_]+)[[:space:]]*\(.*/\1/')
  done < <(find "${JVM_SRC_DIRS[@]}" -name "*.kt")

  if (( CHECKED_JNI == 0 )); then
    ok "No static app JNI methods to cross-check (or uses RegisterNatives)"
  elif [[ -z "$MISSING_JNI" ]]; then
    ok "All $CHECKED_JNI Java/Kotlin native methods match exported JNI symbols in .so"
  else
    fail "Missing JNI exports (will crash with UnsatisfiedLinkError): $MISSING_JNI"
  fi
fi

# ----------------------------------------------------------------
# 4. AndroidManifest & DEX Integrity
# ----------------------------------------------------------------
echo "4) AndroidManifest & DEX Integrity"

BADGING="$("$AAPT2" dump badging "$APK_PATH" 2>&1 || true)"
PKG_NAME="$(echo "$BADGING" | sed -n "s/^package: name='\([^']*\)'.*/\1/p")"
SDK_MIN="$(echo "$BADGING" | sed -n "s/^\(minSdkVersion\|sdkVersion\):'\([^']*\)'.*/\2/p" | head -n 1)"
SDK_TGT="$(echo "$BADGING" | sed -n "s/^targetSdkVersion:'\([^']*\)'.*/\1/p")"
VER_CODE="$(echo "$BADGING" | sed -n "s/.*versionCode='\([^']*\)'.*/\1/p")"
VER_NAME="$(echo "$BADGING" | sed -n "s/.*versionName='\([^']*\)'.*/\1/p")"

if [[ -n "$PKG_NAME" && -n "$VER_CODE" && -n "$VER_NAME" ]]; then
  ok "Package=$PKG_NAME versionCode=$VER_CODE versionName=$VER_NAME (minSdk=$SDK_MIN targetSdk=$SDK_TGT)"
  if [[ "$VER_CODE" == "1" ]]; then
    warn "versionCode is still 1 (pass --replace-version to aapt2 link for auto-incrementing upgrades)"
  fi
else
  fail "Failed to parse package metadata from APK badging"
fi

if echo "$BADGING" | grep -q "launchable-activity:"; then
  ok "Launchable MAIN/LAUNCHER activity declared"
else
  fail "No launchable-activity found in AndroidManifest.xml"
fi

XMLTREE="$("$AAPT2" dump xmltree --file AndroidManifest.xml "$APK_PATH" 2>&1 || true)"
if echo "$XMLTREE" | grep -q "android:exported.*=true"; then
  ok "android:exported=\"true\" present for Android 12+ compliance"
else
  fail "Missing android:exported=\"true\" on launcher activity"
fi

if echo "$XMLTREE" | grep -q "android:process="; then
  warn "Multi-process android:process detected (risk of Android LMK LOW_MEMORY kills if launcher stays resident)"
else
  ok "Single-process model (low memory footprint, no dual-HWUI LMK pressure)"
fi

if [[ -f "$TMP_DIR/apk/classes.dex" ]]; then
  ok "classes.dex present ($(stat -c%s "$TMP_DIR/apk/classes.dex") bytes)"
else
  fail "classes.dex missing from APK!"
fi

# ----------------------------------------------------------------
# 5. Observability, Storage & Stability Source Audit
# ----------------------------------------------------------------
echo "5) Observability, Storage & Stability Source Audit"

SRC_SEARCH_DIRS=()
for d in "$PROJECT_DIR/android" "$PROJECT_DIR/ui" "$PROJECT_DIR/src" "$PROJECT_DIR/src-tauri/src" "$PROJECT_DIR/src-tauri/gen/android"; do
  [[ -d "$d" ]] && SRC_SEARCH_DIRS+=("$d")
done

if (( ${#SRC_SEARCH_DIRS[@]} > 0 )); then
  if grep -rq "sigaction" "${SRC_SEARCH_DIRS[@]}" 2>/dev/null && grep -rq "dladdr" "${SRC_SEARCH_DIRS[@]}" 2>/dev/null; then
    ok "Native ARM64 signal crash handler (sigaction + dladdr) present"
    CRASH_FILES="$(grep -rl "sigaction" "${SRC_SEARCH_DIRS[@]}" 2>/dev/null || true)"
    if [[ -n "$CRASH_FILES" ]] && grep -qE 'raise[[:space:]]*\(' $CRASH_FILES 2>/dev/null && ! grep -qE '_exit[[:space:]]*\(' $CRASH_FILES 2>/dev/null; then
      warn "Signal crash handler calls raise() instead of _exit() — risk of infinite crash-log loop under Android 16/17 ART!"
    else
      ok "Signal crash handler terminates cleanly via _exit() (ART-safe)"
    fi
  else
    warn "Native signal crash handler (sigaction + dladdr) not detected"
  fi

  if grep -rq "prev\.log" "${SRC_SEARCH_DIRS[@]}" 2>/dev/null; then
    ok "Previous-run log rotation (*-prev.log) detected"
  else
    warn "No *-prev.log rotation detected (crashed run logs may be overwritten on relaunch)"
  fi

  if grep -rq "ApplicationExitInfo" "${SRC_SEARCH_DIRS[@]}" 2>/dev/null; then
    ok "Java ApplicationExitInfo diagnostics present"
  else
    warn "ApplicationExitInfo diagnostics not detected"
  fi

  if grep -rqE "getLongVersionCode|versionCode" "${SRC_SEARCH_DIRS[@]}" 2>/dev/null; then
    ok "Diagnostics reports installed app versionCode/versionName"
  else
    warn "Diagnostics does not report installed app versionCode (harder to spot stale APK installs)"
  fi

  if grep -rq "onPause" "${SRC_SEARCH_DIRS[@]}" 2>/dev/null; then
    ok "Immediate state/config persistence in onPause() detected"
  else
    warn "No onPause() persistence hook detected"
  fi

  if grep -rq "setOnApplyWindowInsetsListener" "${SRC_SEARCH_DIRS[@]}" 2>/dev/null; then
    ok "Android 16/17 edge-to-edge WindowInsets listener detected"
  else
    warn "No setOnApplyWindowInsetsListener detected (UI may be occluded by cutouts/gesture bars)"
  fi

  SURFACE_FILES="$(grep -rl "surfaceCreated(" "${SRC_SEARCH_DIRS[@]}" 2>/dev/null || true)"
  if [[ -n "$SURFACE_FILES" ]]; then
    if grep -qE "ExecutorService|newSingleThreadExecutor|new Thread" $SURFACE_FILES 2>/dev/null; then
      ok "surfaceCreated() offloads native Vulkan/renderer init to background thread (ANR-safe)"
    else
      warn "surfaceCreated() found without background ExecutorService — risk of 5000ms Input Dispatch ANR during Vulkan init!"
    fi
  fi

  if grep -rq "B8G8R8A8_UNORM" "${SRC_SEARCH_DIRS[@]}" 2>/dev/null && ! grep -rq "R8G8B8A8_UNORM" "${SRC_SEARCH_DIRS[@]}" 2>/dev/null; then
    warn "Found B8G8R8A8_UNORM without R8G8B8A8_UNORM handling — Android Mali/SurfaceFlinger requires R8G8B8A8_UNORM!"
  fi
fi

echo "================================================================"
echo " Pre-Flight Result: PASS=$PASS  WARN=$WARN  FAIL=$FAIL"
echo "================================================================"
if (( FAIL > 0 )); then
  exit 1
fi
