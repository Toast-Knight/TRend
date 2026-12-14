# Android

TRend runs on 64-bit ARM Android (`aarch64-linux-android`), Android 5.0 (API 21) and newer.
It is the same renderer as everywhere else: there is no separate Android version, only a few
backends that are switched off there.

## Getting it

Each [GitHub release](https://github.com/Toast-Knight/TRend/releases) has a ready package,
`trend-<version>-android-aarch64.tar.gz`, with:

```text
bin/trend-test-viewer   a media viewer for the terminal
lib/libtrend.so         the library and its C interface
include/trend.h         the C header
samples/                a PNG and a GIF to try
```

To build it yourself you need an Android NDK. Point `ANDROID_NDK_HOME` at it (or unpack it in
the repository root as `android-ndk-*`), then run:

```text
scripts\build-android.bat       on Windows
./scripts/build-android.sh      on Linux, macOS or WSL
```

Both build the whole workspace for Android and leave the package in
`dist/android/aarch64-linux-android`. `ANDROID_API_LEVEL` raises the lowest Android version
the build accepts (21 by default).

## In Termux

Copy the package into Termux's home folder (shared storage won't let files run), then:

```sh
chmod +x bin/trend-test-viewer
./bin/trend-test-viewer samples/ColorTest.gif
./bin/trend-test-viewer --probe 80x24 10 samples/ColorTest.png
```

After `termux-setup-storage`, pictures on the phone are under `~/storage`. Colour depth comes
from `TERM`, `COLORTERM` and `NO_COLOR` as on any other system. An unknown or `dumb` terminal
gets plain monochrome text.

## In your own app

From Rust, depend on the crates as usual and build for `aarch64-linux-android` with the NDK's
clang as the linker:

```toml
# .cargo/config.toml
[target.aarch64-linux-android]
linker = "/path/to/ndk/toolchains/llvm/prebuilt/linux-x86_64/bin/aarch64-linux-android21-clang"
```

From C, C++ or anything that can call C (a JNI layer, for one), link `libtrend.so` and include
`trend.h`; [the C interface](../ffi.md) is the same as on the desktop. TRend only ever opens
the paths it is given, so storage permissions stay with your app.

## What works

| Part | On Android |
| --- | --- |
| Core rendering and every colour depth | Checked on a device |
| PNG, JPEG and GIF, still and animated | Checked on a device |
| WebP (still and animated), BMP, TIFF | Built in (plain Rust) |
| Terminal output and resizing (`trend-term`) | Builds; the packaged viewer uses it |
| 3D, big text, the interface kit | Build; nothing Android-specific in them |
| Video: MP4, MKV, WebM and MOV (H.264, HEVC, VP8, VP9) | Checked on a device, through the phone's own decoders (feature `android`) |
| Sound output (`trend-audio`) | Left out; the mixer still works into your own buffers |
| Graphics card (`trend-gpu`) | Builds; Termux usually can't reach the GPU, so it stays on the CPU |

"Checked on a device" means a real phone ran it. The rest builds and links for Android on every
release, but hasn't been tried on a phone since.

Nothing on Android needs a native library beyond what every phone has: the decoders are plain
Rust, video uses the Media NDK that every Android has, and the Windows and Linux video
backends (Media Foundation, libvpx, OpenH264) are never
built for Android.

## Memory

Animations keep one canvas and decode as they play, instead of holding every frame. On
Android the default cap on that working set is 96 MiB (256 MiB on the desktop); frame count,
size, decoder memory and the shortest frame time are all separate limits in
`trend_animation::DecodeLimits`.

The core starts threads only when you call the `Surface` methods ending in `_parallel`, and
`trend-ui-media` decodes thumbnails on a background thread. Everything else runs where you
call it, so a phone app stays in charge of its own threads.

## The apps

ExploreMinal and TRend Beat both build for Termux. ExploreMinal has `build_android.bat` and
`build_android.sh` that package it with a short readme; Beat runs silently on Android for now.
See their READMEs under [`apps/`](../../apps/).

## Still to do

- **Sound**, which needs Oboe; it only builds inside an Android app, not a plain Termux program.
