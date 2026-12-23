# Experimental ROCKNIX ARM64 build

[Leer esta guía en español](rocknix_esp.md)

This is an experimental, read-only build for the XF40H. The device report describes an AArch64 little-endian Cortex-A35, glibc 2.40, Linux 6.12.79, SDL2 approximately 2.32.10, Sway and Wayland at 720×720. These observations come from the user's diagnostic. Runtime compatibility has not yet been verified on the device.

## Build and download

After the repository is made available on GitHub, open Actions and run **Experimental ROCKNIX ARM64** manually. The workflow uses an Ubuntu 24.04 ARM64 runner, installs SDL2 development files, runs checks and builds with the generic AArch64 CPU baseline and Cargo.lock. It uploads `retrotree-rocknix-arm64-experimental` as an Actions artifact. No release is published.

The archive contains the executable, launcher, GPL license, third-party notices and license texts, project source archive and ELF report. The executable dynamically links the runner's SDL2. SDL2 2.32.10 is built separately as an ABI reference and is not bundled. The verifier checks ELF64, AArch64, endianness, interpreter, SDL2 dependency, directly imported SDL symbols and glibc symbol versions through 2.40. Other shared libraries and the actual firmware's SDL build still need on-device validation. A passing report does not guarantee Wayland or hardware compatibility.

## Manual installation

1. Extract the artifact and then the `.tar.gz` archive.
2. Copy `retrotree` to `/storage/.config/retrotree/retrotree` and `RetroTree.sh` to `/storage/.config/modules/RetroTree.sh`. Make both executable with `chmod +x` on the device.
3. Run RetroTree from the ROCKNIX modules menu. The launcher creates only `/storage/.config/retrotree/cache/` and passes `/roms` as the scan root. It does not write to the ROM library.
4. To uninstall, remove only the two installed files and the RetroTree configuration directory after reviewing its contents. Nothing is installed into `/usr/bin`, `/flash` or the system partition.

## Launcher and storage

The launcher sources `/etc/profile`, preserves SDL and Wayland environment variables and uses `set_kill` when provided, following the upstream module pattern. It requests SDL desktop fullscreen with `RETROTREE_FULLSCREEN=1`. The inspected upstream profile did not establish a stable `sway_fullscreen` interface, so the launcher does not invoke it. Check the device's function definitions before adopting a firmware-specific Sway helper.

SDL2 loads `SDL_GAMECONTROLLERCONFIG_FILE` itself when initializing the GameController subsystem. The firmware's symlink is left untouched. The normalized SDL controller API is preferred. Trigger axes activate at 16,000 and release at 12,000, independently per controller. Raw joystick mappings are only used for devices SDL does not recognize as controllers. The XF40H raw button numbers are not universal.

The explicitly selected root is resolved once, allowing `/roms` to point to `/storage/roms`. Internal links and mount boundaries are not traversed. Linux uses descriptor-relative `openat2` with beneath, no-symlink and no-cross-device restrictions. A missing or blocked syscall fails closed. The initial root can be a mount. `/roms2` is offered only when present; equivalent root aliases are deduplicated. Distinct directories on the same volume remain accessible. `/storage/games-external` is not auto-added or summed as another volume.

Linux cache identity requires a unique matching `/dev/disk/by-uuid` entry and root identity. UUIDs are treated as opaque bytes, including exFAT's different format. If identity is unavailable or ambiguous, the index is held in memory without persistent reuse. exFAT inode stability across reboots remains unverified. Device names such as `mmcblk0` and `mmcblk1` are never hardcoded. System paths are rejected as scan roots. The index is never authority for destructive operations, which remain disabled.

## Hardware validation

- Confirm app startup, Wayland rendering, fullscreen, 720×720 legibility and physical D-pad, ABXY, shoulders, triggers, Start and Select.
- Check `/roms` resolves to the expected mount, and that the same exFAT partition is not counted twice. Check `/roms2` only if present.
- Observe RSS and peak memory with the device's available tools. Record scan, load, cancellation and clean exit times.
- Restart and verify cache reuse and stable root/volume identity. Repeat after reboot and SD replacement. Record exFAT inode/identity changes and any cache fallback.
- Verify updates using only a disposable test directory. Keep all deletion actions disabled.

## References

- [ROCKNIX profile functions](https://github.com/ROCKNIX/distribution/blob/26aa6ba077cbb165e1d03605128f35fbf6751c48/projects/ROCKNIX/packages/rocknix/profile.d/001-functions)
- [ROCKNIX module example](https://github.com/ROCKNIX/distribution/blob/26aa6ba077cbb165e1d03605128f35fbf6751c48/projects/ROCKNIX/packages/misc/modules/sources/commander.sh)
- [SDL 2.32.10 controller initialization](https://github.com/libsdl-org/SDL/blob/5d249570393f7a37e037abf22cd6012a4cc56a71/src/joystick/SDL_gamecontroller.c)
