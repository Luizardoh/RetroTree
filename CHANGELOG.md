# Changelog

All notable user-facing changes to RetroTree are recorded here. This project follows [Keep a Changelog 1.1.0](https://keepachangelog.com/en/1.1.0/) and [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

Experimental alpha builds listed below were development artifacts and were not published as official GitHub Releases. The repository has no corresponding tags. Historical assignments are reconstructed from the available Git history and project records, so details that cannot be attributed with confidence are omitted.

## [Unreleased]

### Fixed
- Add explicit analyzer, Manager, ABI, dependency, version, checksum, and archive diagnostics to the Experimental ROCKNIX ARM64 workflow.

## [0.1.0-alpha.6] - Experimental build prepared, not published

### Fixed
- Refresh affected parent-directory metadata before reconciling post-deletion child listings, preventing a later safe deletion from using stale index observations.
- Keep analyzer and Manager versions independent. The offline Manager validation now recognizes analyzer alpha.6 as newer than alpha.2.

## [0.1.0-alpha.5] - Experimental build prepared, not published

### Changed
- Keep the global selection active by default. X selects or deselects the focused item, while Select clears the selection.
- Make contextual actions state their scope explicitly and show selection feedback consistently in the map and list.
- Keep the focused route readable as one left-aligned path.

### Fixed
- Reconcile cached incomplete branches during Smart updates even when their immediate child listing is unchanged, and recursively index newly discovered directories.
- Keep zero-size treemap groups within one real parent and retain map/list context without switching views on open. Redraw the visible list window on timed navigation repeats and cap SDL event work per frame.

## [0.1.0-alpha.4] - Experimental build prepared, not published

### Added
- Keep a valid cached index available for navigation while Smart checks run asynchronously.
- Publish bounded reconciled index snapshots, preserve navigation and selection, and allow explicit Smart cancellation.
- Add opt-in per-route Smart diagnostics and Windows COW memory measurements for 1k/10k/100k fixtures.
- Add the START + SELECT exit chord, a scan-mode submenu with persisted preference, and a virtual treemap group for known zero-size entries.

### Fixed
- Remove the startup navigation lock caused by transferring the only index session to the Smart worker.
- Prevent START + SELECT from firing either individual action, clarify scan-mode selection, and make complete zero-size entries reachable from the treemap without inventing storage size.

## [0.1.0-alpha.3] - Experimental build prepared, not published

### Added
- Global multi-selection across directories and explicit individual and collective contextual actions.
- Separate selection clearing actions in the contextual and main menus.

### Changed
- Improved selection counter, label colors, controller guidance and focused-path layout.
- Smart refresh reconciles known incomplete branches while retaining selective traversal.

### Fixed
- Corrected incomplete indexing of a newly discovered nested directory tree when parent metadata did not reveal a listing difference.

## [0.1.0-alpha.2] - Experimental build, date not recorded

### Added
- Experimental RetroTree Manager distribution packaging and offline analyzer package support.
- Safe deletion and localized index refresh on supported platforms.
- Contextual deletion icons with a safe renderer fallback for unknown decorative icons.

### Changed
- Refined Smart refresh, controller navigation and treemap readability.

## [0.1.0-alpha.1] - Experimental build, date not recorded

### Added
- Initial experimental storage explorer with indexed file navigation, treemap and list views, persistent cache and SDL2 controller input.

### Note
- The repository history and progress records do not identify a definitive release date or a complete user-facing change list for this experimental build.
