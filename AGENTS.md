# Agent notes

Read this file first, then `docs/README.md`.

## Project

Hesperus Emulator emulates the Panasonic LUMIX DC-S9 at the hardware level. License: GPL-3.0-or-later. Rust workspace, toolchain pinned in `rust-toolchain.toml`.

Prose and titles use the full name, Hesperus Emulator. Code keeps the short name: crates are `hesperus-*`, the CLI is `hesperus`, and the copyright line says "Hesperus contributors". Repository: https://github.com/hesperus-project/hesperus-emulator.

## Rules

- Never commit, print in full, or paste into issues anything from `private/`: firmware, dumps, keys, datasheets, captures. Tests use synthetic data only. See `docs/legal.md`.
- Never add GPL-2.0-only code or dependencies (QEMU, Unicorn and most of MAME's drivers are GPL-2.0-only or mixed). `cargo deny check licenses` must pass.
- Every source file starts with the SPDX header:
  ```rust
  // SPDX-License-Identifier: GPL-3.0-or-later
  // Copyright (C) 2026 Hesperus contributors
  ```
- Hardware behaviour comes from evidence: dumps, captures, datasheets, or tests on a real camera. Record the source in `docs/hardware.md` or the commit message. Don't guess register layouts; model unknown blocks with `StubDevice` and the bus's unmapped-access log.
- Keep comments short and add them after the code is done.
- No AI co-author trailers in commits.
- Test logins, where any are needed, are `admin` / `admin`.

## Commands

```sh
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check            # licenses, advisories, sources
cargo run -p hesperus-gui
cargo run -p hesperus-cli -- private
cargo test -p hesperus-gui --release -- --ignored snapshots   # renders the GUI to target/snapshots; needs private/photos
cargo test -p hesperus-gui --release -- --ignored showcase    # README images in docs/images; plain drawing, no photos
cargo test -p hesperus-gui --release -- --ignored install_snapshots   # install card and SD card panel to target/snapshots
```

## Where things live

- `crates/hesperus-core`: machine-independent pieces. No S9 knowledge here.
- `crates/hesperus-firmware`: file formats. No emulation here.
- `crates/hesperus-s9`: everything S9-specific, including the private folder layout (`src/private.rs`).
- `crates/hesperus-cli`, `crates/hesperus-gui`: frontends. Keep emulation logic out of them.
- `crates/hesperus-gui/src/camera/geom.rs`: every position on the body, measured on Panasonic's product photos. The photos themselves stay in `private/photos`.
- `packaging/` and `.github/workflows/release.yml`: release packages for Windows, Linux and macOS. Pushing a `v*` tag that matches the version in `Cargo.toml` builds them and attaches them to the GitHub release. `packaging/about.toml` must accept the same licences as `deny.toml`.
- `docs/images/logo.svg`: the logo, the evening star on a processor chip. Hesperus Project and Hesperus Novem have their own logos in their repositories. The PNG icons are drawn from it: `crates/hesperus-gui/assets/icon.png`, `packaging/macos/icon-1024.png` and the Android launcher icons in `packaging/android`. These are an adaptive icon with a monochrome layer for themed icons, PNGs for Android 7.1 and older, and the 512 px Play Store icon. No Android build uses them yet.
