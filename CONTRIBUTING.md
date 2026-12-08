# Contribute

Open an issue to report a bug or to ask for a change. Open a pull request
against `main`.

```bash
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
```

`recipes/` holds the setup of each tool. Other Architect applications also read
these files, so a change to their format needs a maintainer to agree.

## Release (maintainers)

1. In one pull request, increase `version` in `Cargo.toml`, run `cargo check`
   to update `Cargo.lock`, and add a `## <VERSION>` section to
   `rs/cli/CHANGELOG.md`.
2. After the merge, run the **Release** workflow on `main`.
