#!/usr/bin/env bash
# Odin-adapted AERA cellular provider: static aarch64 ELF.
# Run inside WSL. CRITICAL: --sysroot and every source/output path must be a
# WINDOWS path (F:/..., I:/...), because the CXX wrapper invokes clang.exe on
# Windows; a /mnt/f/... path handed to clang.exe silently resolves to nothing.
set -u

# Override these if the NDK or repo lives elsewhere.
NDK_ROOT="${NDK_ROOT:-F:/DevCache/android/sdk/ndk/android-ndk-r29}"
REPO_ROOT="${REPO_ROOT:-$(cd "$(dirname "$0")/../.." && pwd -P)}"
# The CXX wrapper is a Windows .cmd; WSL sees it without the extension.
NDK="$NDK_ROOT/toolchains/llvm/prebuilt/windows-x86_64"
CXX="$NDK/bin/aarch64-linux-android33-clang++"
SYSROOT="$NDK_ROOT/toolchains/llvm/prebuilt/windows-x86_64/sysroot"

# Source lives in this directory; the output goes to out/ next to the repo root.
D="$(pwd -P)"
OUT="$REPO_ROOT/out/aera-cellular-provider"

# The paths handed to clang must be Windows-style.
to_win() { echo "$1" | sed 's|^/mnt/\([a-z]\)|\1:|; s|^/\([a-z]\):|\1:/|; s|/|\\|g'; }
D_WIN="$(to_win "$D")"
OUT_WIN="$(to_win "$OUT")"
SYSROOT_WIN="$(to_win "$SYSROOT")"

"$CXX" --sysroot="$SYSROOT_WIN" -static -O2 -std=c++20 \
  -I"$D_WIN" -I"$D_WIN\\vendor" \
  -o "$OUT_WIN" \
  "$D_WIN\\daemon.cpp" "$D_WIN\\runtime.cpp" "$D_WIN\\session.cpp" \
  "$D_WIN\\vendor\\jsoncpp.cpp" "$D_WIN\\vendor\\sha256.c"

echo "built $OUT"
