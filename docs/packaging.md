# Packaging

Generated artifacts have one authoritative root: `dist/`. Delete and recreate
packages from source; do not hand-edit or commit them.

## Windows x64

```powershell
.\scripts\build-windows.bat
```

This builds the all-feature release workspace, copies the declared runtime,
headers, import library, examples, samples, notices, and docs into
`dist/windows`, writes a sorted `manifest.sha256`, and runs package probes.
Run `scripts/validate-package.ps1` to validate an existing package.

## Linux x64

```bash
./scripts/build-linux.sh
```

This produces and smoke-tests `dist/linux`. Optional video features still use
the compatible system libvpx/OpenH264 runtime on the destination host.

## Android ARM64

```text
.\scripts\build-android.bat     on Windows
./scripts/build-android.sh      on Linux, macOS or WSL
```

Either one builds for 64-bit ARM Android with the NDK and packages the viewer, `libtrend.so`,
the header and two sample pictures under `dist/android/aarch64-linux-android`. The phone is the
only place they can run, so the Linux script checks they are at least ARM64 files.
[platforms/android.md](platforms/android.md) covers the NDK, Termux and what works there.

Each package includes its own README. SHA-256 manifests make file contents
repeatable; compiler and platform metadata can still affect produced binaries.
Tagged release archives and their top-level checksums are produced by the
process in [releasing.md](releasing.md).