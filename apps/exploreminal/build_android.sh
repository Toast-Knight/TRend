#!/usr/bin/env bash
# Builds ExploreMinal for 64-bit ARM Android (for Termux) and packages it as
# dist/exploreminal-android-arm64.tar.gz. Windows has build_android.bat next to this file.
# Needs an Android NDK: set ANDROID_NDK_HOME, or unpack one in the TRend folder as android-ndk-*.
set -euo pipefail

cd "$(dirname "$0")"

api="${ANDROID_API_LEVEL:-21}"
ndk="${ANDROID_NDK_HOME:-${ANDROID_NDK_ROOT:-}}"
if [[ -z "$ndk" ]]; then
    for candidate in ../../android-ndk-*/; do
        [[ -d "$candidate" ]] && ndk="$(cd "$candidate" && pwd)" && break
    done
fi
if [[ -z "$ndk" || ! -d "$ndk" ]]; then
    echo "error: no Android NDK found. Set ANDROID_NDK_HOME." >&2
    exit 1
fi

case "$(uname -s)" in
    Linux) host=linux-x86_64 ;;
    Darwin) host=darwin-x86_64 ;;
    *) echo "error: use build_android.bat on Windows." >&2; exit 1 ;;
esac
tools="$ndk/toolchains/llvm/prebuilt/$host/bin"
clang="$tools/aarch64-linux-android$api-clang"
[[ -x "$clang" ]] || { echo "error: $clang is missing." >&2; exit 1; }

if command -v rustup >/dev/null; then
    rustup target add aarch64-linux-android >/dev/null
fi

export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$clang"
export CC_aarch64_linux_android="$clang"
export AR_aarch64_linux_android="$tools/llvm-ar"
cargo build --release --target aarch64-linux-android

package="dist/exploreminal-android-arm64"
rm -rf "$package"
mkdir -p "$package"
cp target/aarch64-linux-android/release/exploreminal "$package/"
cp packaging/android/README.txt "$package/"
tar -czf dist/exploreminal-android-arm64.tar.gz -C dist exploreminal-android-arm64

echo "Android package ready: dist/exploreminal-android-arm64.tar.gz"
