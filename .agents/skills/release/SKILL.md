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
4. Open a pull request at the source and merge it. Wait until
   `architect-xyz/arc-cli` has the change.
5. Start the workflow there, on `main`:

   ```bash
   gh workflow run release.yml -R architect-xyz/arc-cli --ref main
   ```

To release the `provider` add-on, do the same with the `Cargo.toml` and the
`CHANGELOG.md` in `addons/provider/`, and start `release-addon.yml`. Its release
is `arc-provider-v<version>`.

The workflow refuses a version that is already released or has no changelog
section. It builds macOS and Linux (Intel and Arm) and makes the GitHub release
`v<version>` with a checksum for each file.
