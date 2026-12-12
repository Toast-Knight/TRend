# Releasing TRend

TRend release tags use `vMAJOR.MINOR.PATCH`. Every workspace package must use
the same version, and [../CHANGELOG.md](../CHANGELOG.md) must contain a matching
section.

## Prepare

1. Update every workspace `Cargo.toml` version and refresh `Cargo.lock`.
2. Move completed changelog entries from `Unreleased` into a dated version.
3. Run the complete local validation:

```powershell
.\scripts\validate-repository.ps1 -IncludeLinux -IncludeAndroid
.\scripts\validate-release.ps1 -Tag v0.1.1
```

4. Commit the release state and push it normally so CI passes.

## Publish

Create and push an annotated tag only after the commit passes CI:

```powershell
git tag -a v0.1.1 -m "TRend 0.1.1"
git push origin v0.1.1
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
```

`cargo package -p <name>` first shows exactly what would be uploaded and builds it. A published
version cannot be changed or removed, only yanked, so a fix is always a new version.
