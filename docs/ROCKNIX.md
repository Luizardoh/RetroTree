# Experimental ROCKNIX ARM64 build

[Leer esta guía en español](rocknix_esp.md)

This experimental, read-only build was tested successfully on an XF40H running AURKNIX, derived from ROCKNIX. The device reported AArch64 Cortex-A35, glibc 2.40, Linux 6.12.79, SDL2 2.32.10, Sway and Wayland at 720×720. Gamepad navigation and scanning responsiveness worked. This validates the tested build and firmware only. Phase 4.1 changes still require physical validation.

## Build and download

After the repository is made available on GitHub, open Actions and run **Experimental ROCKNIX ARM64** manually. The workflow uses an Ubuntu 24.04 ARM64 runner, installs SDL2 development files, runs checks and builds with the generic AArch64 CPU baseline and Cargo.lock. It uploads `retrotree-rocknix-arm64-experimental` as an Actions artifact. No release is published.

The archive contains the executable, launcher, GPL license, third-party notices and license texts, project source archive and ELF report. The executable dynamically links the runner's SDL2. SDL2 2.32.10 is built separately as an ABI reference and is not bundled. The verifier checks ELF64, AArch64, endianness, interpreter, SDL2 dependency, directly imported SDL symbols and glibc symbol versions through 2.40. Other shared libraries and the actual firmware's SDL build still need on-device validation. A passing report does not guarantee Wayland or hardware compatibility.

## Manual installation

1. Extract the artifact and then the `.tar.gz` archive.
2. Copy `retrotree` and `RetroTree.sh` to `/storage/.config/retrotree/`. Make the executable and launcher executable with `chmod +x`.
3. Copy `090-retrotree` to `/storage/.config/autostart/` and make it executable. The tested firmware runs custom autostart scripts after its module sync, which otherwise removes custom launchers using `rsync --delete`.
4. Run RetroTree from Tools after reboot. The autostart script restores `/storage/.config/modules/RetroTree.sh`. The launcher uses `/roms` and stores its cache in `/storage/.config/retrotree/cache/`.
5. To uninstall, review and remove the RetroTree files, autostart script and configuration directory. Nothing is installed into `/usr/bin`, `/flash` or the system partition.

This autostart ordering was verified on the user's AURKNIX firmware. Other ROCKNIX variants may differ.

## Launcher and storage

The launcher sources `/etc/profile`, preserves SDL and Wayland environment variables and uses `set_kill` when provided, following the upstream module pattern. It requests SDL desktop fullscreen with `RETROTREE_FULLSCREEN=1`. The inspected upstream profile did not establish a stable `sway_fullscreen` interface, so the launcher does not invoke it. Check the device's function definitions before adopting a firmware-specific Sway helper.

SDL2 loads `SDL_GAMECONTROLLERCONFIG_FILE` itself when initializing the GameController subsystem. The firmware's symlink is left untouched. The normalized SDL controller API is preferred. Trigger axes activate at 16,000 and release at 12,000, independently per controller. Raw joystick mappings are only used for devices SDL does not recognize as controllers. The XF40H raw button numbers are not universal.

The explicitly selected root is resolved once, allowing `/roms` to point to `/storage/roms`. Internal links and mount boundaries are not traversed. Linux uses descriptor-relative `openat2` with beneath, no-symlink and no-cross-device restrictions. A missing or blocked syscall fails closed. The initial root can be a mount. `/roms2` is offered only when present; equivalent root aliases are deduplicated. Distinct directories on the same volume remain accessible. `/storage/games-external` is not auto-added or summed as another volume.

Linux cache identity requires a unique matching `/dev/disk/by-uuid` entry and root identity. UUIDs are treated as opaque bytes, including exFAT's different format. If identity is unavailable or ambiguous, the index is held in memory without persistent reuse. exFAT inode stability across reboots remains unverified. Device names such as `mmcblk0` and `mmcblk1` are never hardcoded. System paths are rejected as scan roots. The index is never authority for destructive operations, which remain disabled.

## Hardware validation

The user reported VmRSS 60,284 KiB, VmHWM 63,596 KiB and VmSwap 0. The cache was 4.0 MiB, loading took 596 ms after reboot, and an incremental update took 2,489 ms. Tools startup took about 2–3 seconds. The first scan exceeded 99 seconds without a recorded completion time. Cache persistence after reboot was confirmed. Exhaustive detection of external changes remains unverified.

- Confirm app startup, Wayland rendering, fullscreen, 720×720 legibility and physical D-pad, ABXY, shoulders, triggers, Start and Select.
- Check `/roms` resolves to the expected mount, and that the same exFAT partition is not counted twice. Check `/roms2` only if present.
- Observe RSS and peak memory with the device's available tools. Record scan, load, cancellation and clean exit times.
- Restart and verify cache reuse and stable root/volume identity. Repeat after reboot and SD replacement. Record exFAT inode/identity changes and any cache fallback.
- Verify updates using only a disposable test directory. Keep all deletion actions disabled.

## References

- [ROCKNIX profile functions](https://github.com/ROCKNIX/distribution/blob/26aa6ba077cbb165e1d03605128f35fbf6751c48/projects/ROCKNIX/packages/rocknix/profile.d/001-functions)
- [ROCKNIX module example](https://github.com/ROCKNIX/distribution/blob/26aa6ba077cbb165e1d03605128f35fbf6751c48/projects/ROCKNIX/packages/misc/modules/sources/commander.sh)
- [SDL 2.32.10 controller initialization](https://github.com/libsdl-org/SDL/blob/5d249570393f7a37e037abf22cd6012a4cc56a71/src/joystick/SDL_gamecontroller.c)
