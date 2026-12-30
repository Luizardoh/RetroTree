# Changelog

All notable user-facing changes to RetroTree are recorded here. This project follows [Keep a Changelog 1.1.0](https://keepachangelog.com/en/1.1.0/) and [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

Alpha builds are experimental and do not constitute the first official public Beta. Alpha.1 through alpha.5 were untagged development artifacts. Alpha.6 was published as an experimental GitHub pre-release. Historical assignments are reconstructed from the available Git history and project records, so details that cannot be attributed with confidence are omitted.

## [Unreleased]

### Fixed
- Invalidate a changed directory's aggregate completeness when replaying a small delta or refreshing its immediate listing, preserving that state across cache compaction.
- Add explicit analyzer, Manager, ABI, dependency, version, checksum, and archive diagnostics to the Experimental ROCKNIX ARM64 workflow.
- Derive release analyzer expectations from the selected tag and experimental expectations from Cargo, then verify Cargo, executable, and distribution versions without coupling the Manager version to the analyzer.
- Validate the actual nested offline Manager package receipt and both online/offline archive layouts, including the embedded analyzer package checksum.

## [0.1.0-alpha.6.5.5] - Experimental candidate, physical validation pending

### Fixed
- Classify Linux entry identities by filesystem and current mount context. For an explicitly volatile filesystem such as exFAT, a historical directory identity change with the same volume and compatible modification time updates the observed identity without discarding its valid aggregate or completion state.
- Apply the same narrowly scoped policy when replaying listing journal records and validating a historical Ports segment. The policy is runtime-only and preserves RTCACHE4/v2 and RTC/1.
- Keep real metadata, type, volume, listing, access, cancellation, and current-session identity changes on the normal invalidation and reconciliation path.
- Report Smart journal bytes from each completed update instead of subtracting a previous operation's byte count.
- Keep historical or volatile identities outside destructive authorization. Delete targets still require the existing current filesystem revalidation.

### Diagnostics
- Add independent Performance, Smart, and Integrity trace switches. Performance reports operation timings, counts, snapshot publication, journal bytes, and compaction without a diagnostic whole-index walk. `RETROTREE_SMART_TRACE=1` continues to enable the legacy detailed Smart and Integrity output.
- Report historical incomplete states as unknown-origin observations. No historical cause is inferred or persisted.

### Validation status
- Windows offline tests and static checks pass. Linux-specific compilation and XF40H validation remain pending. RT-018 and RT-019 are not considered physically resolved.

## [0.1.0-alpha.6.5.4] - Diagnostic candidate, not published

### Diagnostics
- Trace every observed transition from complete to incomplete with its path, operation, and reason.
- Record Smart snapshot identity and revision from worker publication through UI application, plus Ports composite-index creation and discard.
- Compare Ports sibling completion, aggregate sizes, and generations before and after detail composition and return to the primary index.
- Record incomplete branch state after journal writes, journal replay, initial cache writes, and cache compaction.

### Tests
- Add controlled regression fixtures for Ports composite snapshots and sibling-branch state isolation.
- Preserve the existing compact-cache policy and Alpha 6.5.3 cache-opening diagnostics.

## [0.1.0-alpha.6.5.3] - Experimental candidate, not published

### Added
- Compact the cache on the existing worker after persistent index changes and before a normal exit, while keeping navigation available during background compaction.
- Extend `RETROTREE_SMART_TRACE=1` with Ports aggregate sizes, completion and generation transitions, metadata differences, reconciliation queue/completion, snapshot publication, cache recovery and persistence, and compaction results.

### Known issues
- The reported zero-byte aggregate and recurrent large-scale incomplete-branch recoveries remain open. Diagnostic tracing is intended to capture physical evidence. Automatic compaction is not a confirmed correction for either issue.

## [0.1.0-alpha.6.5.2] - Candidate, not published

### Fixed
- Resolve node paths and selection state through the active Ports snapshot during rendering, rather than mixing detail-local node IDs with the primary session index.
- Rebind browser focus, history, and virtual groups by validated paths and observed node identity when snapshots change, so reused or renumbered slots cannot silently refer to another item.
- Reject invalid node ancestry and malformed cache tree relationships safely. Destructive previews stop when the active index structure or target path cannot be verified.

### Tests
- Add an end-to-end temporary fixture for scan, cache persistence, reopen, Smart refresh, Ports detail load, return to the primary index, and aggregate size/tree checks.

## [0.1.0-alpha.6.5.1] - Candidate, not published

### Fixed
- Use the active composite Ports index for both map and list navigation, so detailed descendants remain visible after asynchronous loading.
- Preserve the browser checkpoint across Ports detail loads, including cancellation, so Back returns through the existing directory history.
- Treat corrupt or truncated secondary Ports segments as unavailable derived data and rebuild the selected installation from the filesystem while retaining the valid primary cache.
- Avoid retrying an unchanged incomplete listing when it contains stable `Boundary` or `Unknown` entries that cannot be traversed or applied as ordinary child updates. Keep the branch marked incomplete and continue checking recoverable child directories.

### Diagnostics
- Add opt-in Ports segment and controller navigation traces to distinguish cache fallback, identity/generation mismatch, physical input edges, and intentional repeat timers.
- Log bounded scanner issue paths and reasons when `RETROTREE_SMART_TRACE=1` is enabled.

## [0.1.0-alpha.6.5] - Candidate, not published

### Added
- Add adaptive in-process cache compaction after the first map and after persisted session updates. Scheduling requires a valid persistent session, at least 512 journal records, a journal of at least 4 MiB, and a journal at least as large as its base. Smart reconciliation and other worker operations retain priority.
- Aggregate immediate Ports installations in the primary index and load their detailed index asynchronously on demand. Deep Ports persistence remains opt-in and uses independently checksummed atomic segment files.

### Changed
- Introduce RTCACHE4 and regenerate RTCACHE3 caches on first open. User preferences remain separate. The first regeneration may take several minutes and does not modify ROM files.

### Fixed
- Preserve aggregate logical and physical sizes across cache reloads, invalidate aggregate generations when observed installation metadata changes, and force a real subtree refresh for Smart detail openings so nested changes cannot be accepted from the secondary cache alone.
- Keep valid primary cache data until an atomic replacement succeeds and remove obsolete owned Ports segments only after a completed base-cache write.

## [0.1.0-alpha.6] - 2026-12-25

### Fixed
- Refresh affected parent-directory metadata before reconciling post-deletion child listings. This prevents a later safe deletion from using stale index observations. RT-009 was validated on XF40H under ROCKNIX in Manual mode, including safe rejection of external changes.

### Changed
- Publish Alpha 6 as an experimental GitHub pre-release for testing online analyzer updates through RetroTree Manager M2. The release assets include the ROCKNIX ARM64 analyzer package and its SHA-256 sidecar. Analyzer and Manager versions remain independent, and offline Manager validation recognizes analyzer alpha.6 as newer than alpha.2.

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
