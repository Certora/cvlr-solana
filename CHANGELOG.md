# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added
  - `system_program`: models of the System Program's `CreateAccount`, `Assign`,
    `Transfer` and `Allocate`. The Prover applies them to a program's own
    `invoke` and `invoke_signed` calls, with no option and no change to the
    program. It needs a Prover version that substitutes the
    `sol_invoke_signed_rust` syscall. The project's inlining file must inline the
    SDK's `invoke*` functions, `AccountInfo::assign`, `AccountInfo::realloc` and
    `AccountInfo::original_data_len`.
    A rule that assumed such a call changes nothing may now fail.
    A program built for Solana that refers to this crate now exports these models,
    so refer to the crate only in a build for verification.
  - `system_program::cvlr_assume_owner_is_not_small`, for rules in which the new
    owner of an account is an arbitrary key.

### Changed

### Removed

## [0.4.7] 2026-11-12

### Fixed
  - `cvlr_new_account_info` (and so `cvlr_deserialize_nondet_accounts`) reads
    the `is_signer`, `is_writable` and `executable` flags without branching.
    Each account used to add 2^3 paths to a rule, 2^48 for the 16 accounts
    `cvlr_deserialize_nondet_accounts` builds, enough to time out a
    handler-level rule that otherwise verifies in seconds.

## [0.4.6] 2026-10-22

### Added
  - Documentation for every public item; CI fails on undocumented items and broken doc links

### Fixed
  - The `rt` feature builds and links: `solana-sdk` is an optional dependency enabled by it, and it
    enables `cvlr-log/rt`

## [0.4.5] 2026-01-16

### Fixed
  - summary of `spl_burn`
  - Hide static lifetime in `cvlr_new_account_info_unchecked`

## [0.4.3] 2025-04-09

### Added

### Changed
  - Update spl-token and spl-token-2022 version requirements to match

### Removed
  - yank version v0.4.2 because of too many issues with dependency      resolution

## [0.4.2] 2025-04-09

### Added

### Changed
  - Restrict Solana version to v1.18

### Removed
  - yank version v0.4.1 because of too many issues with dependency      resolution


## [0.4.1] 2025-04-08

### Added
  - `pubkey::Pk` is wrapper for Pubkey for easy logging 

### Changed

### Removed

## [0.4.0] - 2025-04-04

### Added
  - prepare release on crates.io
### Changed

### Removed


## [0.3.1] - 2025-04-04

### Added
  - This is the first official release

### Fixed

### Changed

### Removed

[unreleased]: https://github.com/Certora/cvlr-solana/compare/cvlr-solana-v0.4.7...HEAD
[0.4.7]: https://github.com/Certora/cvlr-solana/compare/cvlr-solana-v0.4.6...cvlr-solana-v0.4.7
[0.4.6]: https://github.com/Certora/cvlr/compare/v0.4.5...v0.4.6
[0.4.5]: https://github.com/Certora/cvlr/compare/v0.4.3...v0.4.5
[0.4.3]: https://github.com/Certora/cvlr/compare/v0.4.2...v0.4.3
[0.4.2]: https://github.com/Certora/cvlr/compare/v0.4.1...v0.4.2
[0.4.1]: https://github.com/Certora/cvlr/releases/tag/v0.4.0...v0.4.1
[0.4.0]: https://github.com/Certora/cvlr/releases/tag/v0.3.1...v0.4.0
[0.3.1]: https://github.com/Certora/cvlr/releases/tag/v0.3.1