# Third-party notices

RetroTree is licensed GPL-3.0-or-later. Third-party components retain their licenses.

## Distributed assets

- DejaVu Sans 2.37 is in `assets/DejaVuSans.ttf`. The Bitstream Vera and Arev notices and redistribution terms are in `assets/DejaVu-LICENSE.txt`. See the [DejaVu release](https://github.com/dejavu-fonts/dejavu-fonts/releases/tag/version_2_37).
- Material Symbols Rounded by Google is licensed under Apache-2.0. Original SVGs and the license are in `assets/material-symbols/`, from [revision 10ecc14790612ca8fd164e3f4ffe9c16fc50d5b7](https://github.com/google/material-design-icons/tree/10ecc14790612ca8fd164e3f4ffe9c16fc50d5b7/symbols/web). The embedded alpha atlas is rasterized from those SVGs.

## Rust and SDL

- `fontdue` 0.9.3 offers MIT, Apache-2.0 or Zlib. Its font parser and other transitive crates have their own licenses.
- `sdl2` 0.38.0 declares MIT and `sdl2-sys` 0.38.1 declares MIT AND Zlib. Windows builds bundle SDL2 and link it statically. Linux builds link the system SDL2 dynamically, and the ROCKNIX archive does not redistribute that library.
- `rustix` and `linux-raw-sys` offer Apache-2.0 with LLVM exception, Apache-2.0 or MIT. Windows bindings, build tools and other crates have separate permissive licenses.
- The package script collects license texts and an inventory from the exact Cargo.lock resolution, including build and platform-specific dependencies. It also includes the Rust library copyright and license texts. The bundled SDL source contains additional notices for components such as hidapi and yuv2rgb.

Review the generated inventory and the actual distribution contents before publishing. The inventory deliberately includes dependencies for other platforms and build time.
