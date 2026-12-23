# Material Symbols

Original filled, 24 px Material Symbols Rounded SVGs are stored in `assets/material-symbols/`. Source revision `10ecc14790612ca8fd164e3f4ffe9c16fc50d5b7` of [Google's repository](https://github.com/google/material-design-icons/tree/10ecc14790612ca8fd164e3f4ffe9c16fc50d5b7/symbols/web). The original Apache-2.0 license is stored beside them.

To regenerate the embedded atlas during development, install resvg 0.45.1 and Pillow 12.3.0 in a development environment, then run

```sh
python scripts/generate-icon-atlas.py --resvg /path/to/resvg --preview target/atlas-preview.png
```

The script generates 12 and 16 px sizes with two transparent pixels of padding per side. The alpha-only atlas is 17,280 bytes before SDL creates its 69,120-byte RGBA texture. Initial evaluation also rasterized 20, 24 and 32 px. The current interface requests at most 19 px, so these larger sizes were removed from the embedded atlas. No SVG renderer or Python dependency is needed to build or run RetroTree. Regenerate and commit `atlas.alpha` and `atlas.rs` together.
