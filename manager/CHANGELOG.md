# Changelog

All notable user-facing changes to RetroTree Manager are recorded here. This project follows [Keep a Changelog 1.1.0](https://keepachangelog.com/en/1.1.0/) and [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

The listed version is the Manager's independent version. Its experimental alpha build was not published as an official GitHub Release. The repository has no corresponding tags.

## [Unreleased]

### Changed
- Include independent analyzer and Manager changelogs in packaged Manager distributions, outside the analyzer TAR payload.


## [0.1.0-alpha.2] - Experimental, sin publicar

### Added
- Online release pagination, channel filtering, explicit download confirmation and progress reporting.
- Cancellable network waits, bounded responses and Linux package storage space checks.

### Changed
- Prefer verified local packages and prevent automatic downgrades.
- Preserve LF bytes in the manual installation fixture on Windows.

## [0.1.0-alpha.1] - Experimental build, date not recorded

### Added
- Initial experimental Manager for local and online analyzer package workflows, including install, update, migration, repair and uninstall operations.
- Package validation, transaction recovery and offline distribution support.

### Note
- The available repository records do not establish a definitive release date. Online update validation remains separate from the confirmed physical offline update.
