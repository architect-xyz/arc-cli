# Run `just --list` for the recipes.

# Format the Rust code. Needs the nightly rustfmt.
format:
    cargo +nightly fmt --all

# Run the checks that CI runs.
check:
    cargo +nightly fmt --all -- --check
    cargo test --locked --workspace
    cargo clippy --locked --workspace --all-targets -- -D warnings

# Run the CLI of this checkout, for example `just run claude`.
run *args:
    cargo run --bin arc -- {{args}}
