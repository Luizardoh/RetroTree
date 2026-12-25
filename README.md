# RetroTree

RetroTree is an offline, gamepad-first storage explorer for retro handhelds. It displays a hierarchical treemap and a list of indexed files, with safe file deletion available on supported platforms.

## Status

Windows development builds use bundled, statically linked SDL2. Experimental Linux ARM64 builds use the system SDL2 library. ROCKNIX and XF40H execution, physical controls and storage behavior still require on-device validation.

## Build

Rust 1.97.1 is pinned in `rust-toolchain.toml` for local development and CI. Rustup can install it with the listed components. On Windows, install the C++ build tools and CMake. On Linux, install the SDL2 development package and pkg-config.

```sh
cargo build --locked --release
cargo test --locked
```

On Windows, launch with an explicitly selected test directory.

```powershell
cargo run --locked -- --scan-root "C:\path\to\test" --cache-dir "C:\path\to\cache"
```

On Linux, pass an absolute `--scan-root` and a separate `--cache-dir`. On Linux ARM64 the default root is `/roms`. The cache is never an authorization for file operations.

## Controls

Use the D-pad to navigate, A to enter, B to go back, X to select or deselect the focused item, and Y for contextual actions. Selection is always active and can span directories. Select clears the global selection. Start opens the main menu. L1/R1 switch tabs and L2/R2 change map depth. Keyboard equivalents are documented in [UI_SPEC.md](UI_SPEC.md).

## Experimental ROCKNIX build

The **Experimental ROCKNIX ARM64** GitHub Actions workflow runs manually. Its artifact contains the executable, launcher, licenses, source archive and ABI report. Installation and validation steps are in [docs/ROCKNIX.md](docs/ROCKNIX.md). The build has not yet been validated on the XF40H.

## Development

See [PROGRESS.md](PROGRESS.md), [ARCHITECTURE.md](ARCHITECTURE.md) and [ROADMAP.md](ROADMAP.md) for decisions, tests and remaining work. Third-party notices are listed in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

User-facing changes are tracked separately in the [RetroTree changelog](CHANGELOG.md) and the [RetroTree Manager changelog](manager/CHANGELOG.md).

## License

RetroTree is free and open-source software licensed under the GNU General Public License v3.0 or later (GPL-3.0-or-later).

You are free to use, study, modify, and redistribute this software under the terms of the license.

RetroTree is developed for the retro handheld community. Official releases are distributed free of charge.

If you purchased a copy of RetroTree, please note that official releases are available for free through this GitHub repository.

See LICENSE for the full license terms.

Third-party components retain their respective licenses.
