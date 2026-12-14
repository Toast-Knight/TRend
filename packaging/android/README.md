# TRend for Android (ARM64)

```text
bin/       trend-test-viewer, a media viewer for the terminal
lib/       libtrend.so, the library with its C interface
include/   trend.h, the C header
samples/   a PNG and a GIF to try
```

It runs on 64-bit ARM phones and tablets with Android 5.0 or newer.

## Try it in Termux

Copy this folder onto the device (into Termux's home folder works best, since shared storage
does not let files run), then:

```sh
chmod +x bin/trend-test-viewer
./bin/trend-test-viewer samples/ColorTest.png
./bin/trend-test-viewer samples/ColorTest.gif
```

Q quits. 1, 2 and 3 switch between fast, balanced and quality drawing; C, V and S switch
between fitting the picture inside the screen, filling it, and stretching it. Space pauses an
animation. Pictures elsewhere on the device work too, once Termux has storage access
(`termux-setup-storage`):

```sh
./bin/trend-test-viewer ~/storage/pictures/some-photo.jpg
```

For a quick check without the full-screen view, `--probe` draws a few frames and reports how
long they took:

```sh
./bin/trend-test-viewer --probe 80x24 10 samples/ColorTest.png
```

## What works

PNG, JPEG, GIF, WebP (still and animated), BMP and TIFF, in every colour mode the terminal
offers, with resizing as the window changes. Video plays too: MP4, MKV, WebM and MOV with
H.264, HEVC, VP8 or VP9, through the phone's own decoders, without sound for now.

## Using the library

`libtrend.so` and `trend.h` are the same C interface as on the desktop; see `docs/ffi.md` in
the repository. From Rust, depend on the crates instead and build for
`aarch64-linux-android`.

More: https://github.com/Toast-Knight/TRend/blob/main/docs/platforms/android.md
