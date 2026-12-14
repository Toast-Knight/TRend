#!/usr/bin/env bash
# Builds TRend for 64-bit ARM Android (aarch64-linux-android) and packages it under
# dist/android/aarch64-linux-android. Works on Linux, macOS and WSL; Windows has
# build-android.bat next to this file.
#
# Needs an Android NDK. It is found through ANDROID_NDK_HOME or ANDROID_NDK_ROOT, or an
# android-ndk-* folder in the repository root. ANDROID_API_LEVEL picks the lowest Android
# version the build runs on (default 21, which is Android 5.0).
set -euo pipefail

cd "$(dirname "$0")/.."

api="${ANDROID_API_LEVEL:-21}"
ndk="${ANDROID_NDK_HOME:-${ANDROID_NDK_ROOT:-}}"
if [[ -z "$ndk" ]]; then
    for candidate in android-ndk-*/; do
        [[ -d "$candidate" ]] && ndk="$PWD/${candidate%/}" && break
    done
fi
if [[ -z "$ndk" || ! -d "$ndk" ]]; then
    echo "error: no Android NDK found. Set ANDROID_NDK_HOME, or unpack one here as android-ndk-*." >&2
    exit 1
fi

case "$(uname -s)" in
    Linux) host=linux-x86_64 ;;
    # The NDK's macOS tools are universal binaries, filed under x86_64 on every Mac.
    Darwin) host=darwin-x86_64 ;;
    *) echo "error: use build-android.bat on Windows." >&2; exit 1 ;;
esac
tools="$ndk/toolchains/llvm/prebuilt/$host/bin"
clang="$tools/aarch64-linux-android$api-clang"
if [[ ! -x "$clang" ]]; then
    echo "error: $clang is missing. Is ANDROID_API_LEVEL=$api supported by this NDK?" >&2
    exit 1
fi

if command -v rustup >/dev/null; then
    rustup target add aarch64-linux-android >/dev/null
fi

export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$clang"
export CC_aarch64_linux_android="$clang"
export AR_aarch64_linux_android="$tools/llvm-ar"
cargo build --workspace --all-features --release --target aarch64-linux-android

built="target/aarch64-linux-android/release"
package="dist/android/aarch64-linux-android"
rm -rf "$package"
mkdir -p "$package/bin" "$package/lib" "$package/include" "$package/samples"
cp "$built/trend-test-viewer" "$package/bin/"
cp "$built/libtrend.so" "$package/lib/"
cp include/trend.h "$package/include/"
cp packaging/android/README.md "$package/README.md"
cp tests/fixtures/media/ColorTest.png tests/fixtures/media/ColorTest.gif "$package/samples/"
cp LICENSE NOTICE THIRD_PARTY_NOTICES.md "$package/"

# macOS has shasum instead of sha256sum; both print the same lines.
if command -v sha256sum >/dev/null; then sha256=(sha256sum); else sha256=(shasum -a 256); fi
(
    cd "$package"
    find . -type f ! -name manifest.sha256 -print0 \
        | LC_ALL=C sort -z \
        | xargs -0 "${sha256[@]}" \
        | sed 's#  \./#  #' > manifest.sha256
)

# The phone is the only place these can run, so check they are at least ARM64 Android files.
if command -v file >/dev/null; then
    for binary in "$package/bin/trend-test-viewer" "$package/lib/libtrend.so"; do
        if ! file -b "$binary" | grep -q "ARM aarch64"; then
            echo "error: $binary is not an ARM64 file: $(file -b "$binary")" >&2
            exit 1
        fi
    done
fi

echo "Android package: $package"
