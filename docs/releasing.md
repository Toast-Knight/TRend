# Releasing TRend

TRend release tags use `vMAJOR.MINOR.PATCH`. Every workspace package must use
the same version, and [../CHANGELOG.md](../CHANGELOG.md) must contain a matching
section.

## Prepare

1. Change `version` under `[workspace.package]` in the root `Cargo.toml` (every workspace
   package takes it from there), the version the crates ask of each other, and `trend-gpu`'s
   own version, then refresh `Cargo.lock`.
2. Move completed changelog entries from `Unreleased` into a dated version.
3. Run the complete local validation:

```powershell
.\scripts\validate-repository.ps1 -IncludeLinux -IncludeAndroid
.\scripts\validate-release.ps1 -Tag v1.0.0
```

4. Commit the release state and push it normally so CI passes.

## Version numbers

TRend follows semantic versioning. A release that only fixes bugs raises the last number
(1.0.1), one that adds things raises the middle number (1.1.0), and one that would break code
written for an earlier 1.x waits for 2.0.0. The C interface has a version of its own,
`trend_version()`, which changes only when the C interface does.

## Publish

Create and push an annotated tag only after the commit passes CI:

```powershell
git tag -a v1.0.0 -m "TRend 1.0.0"
git push origin v1.0.0
```

The release workflow validates the tag, versions, changelog, formatting, tests,
and Clippy. It then builds validated Windows x64, Linux x64, and Android ARM64
packages, creates platform archives, generates `SHA256SUMS`, and publishes a
GitHub Release. It does not publish to crates.io; that is done by hand (below).

If a release job fails, fix the source and create a new version. Do not move or
replace a published release tag.

## Publish to crates.io

Publishing is done by hand, from a clean checkout of the tagged commit, after `cargo login`.
The crates depend on each other, so they go up in this order:

```text
cargo publish -p trend
cargo publish -p trend-text
cargo publish -p trend-3d
cargo publish -p trend-image
cargo publish -p trend-animation
cargo publish -p trend-video
cargo publish -p trend-term
cargo publish -p trend-media
cargo publish -p trend-ui
cargo publish -p trend-ui-media
cargo publish --manifest-path adapters/gpu/Cargo.toml
```

`trend-gpu` sits outside the workspace, so nothing else needs `wgpu`; that is why it is named by
its manifest instead of `-p`.

`cargo package -p <name>` first shows exactly what would be uploaded and builds it. A published
version cannot be changed or removed, only yanked, so a fix is always a new version.
