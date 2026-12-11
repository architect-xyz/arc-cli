---
name: release
description: Release a new version of `arc`: version bump, changelog section and the Release workflow. Use when a maintainer asks for a release.
---

# Release `arc`

Only a maintainer releases. A release is public and users get it with
`arc update`, so ask before you start the workflow.

1. Choose the version. It must be higher than the newest release. A change that
   breaks a command, a flag or a config file increases the major number.
2. Make a branch. Set `version` in `Cargo.toml`, then run `cargo check` to
   update `Cargo.lock`.
3. Add a `## <version> -- <date>` section at the top of `CHANGELOG.md`. Group
   the entries under `### Added`, `### Changed` and `### Fixed`. Write for a
   user of `arc`.
4. Open a pull request and merge it.
5. Start the workflow on `main`:

   ```bash
   gh workflow run release.yml --ref main
   ```

The workflow refuses a version that is already released or has no changelog
section. It builds macOS and Linux (Intel and Arm) and makes the GitHub release
`v<version>` with a checksum for each file.

After the release, the same workflow publishes the crate `architect-arc` to
crates.io and writes `Formula/arc.rb` in `architect-xyz/homebrew-tap`. A crate
publish cannot be undone: you can only yank a version. These two repository
secrets must exist, or the `crate` and `homebrew` jobs fail:

- `CARGO_REGISTRY_TOKEN`: a crates.io token that may publish `architect-arc`.
- `HOMEBREW_TAP_TOKEN`: a fine-grained token with write access to the contents
  of `architect-xyz/homebrew-tap` only.

If a job fails after the release exists, run the failed jobs again from the
Actions page. Do not run the whole workflow again, because the release exists.
