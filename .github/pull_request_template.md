## What it changes, and why

<!-- A sentence or two. Name the issue it belongs to: "Fixes #12". -->

## How it was tested

<!-- The commands and the systems. For anything one can see, a picture before and after. -->

## Checked

- [ ] `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and
      `cargo test --workspace` pass
- [ ] `packaging/check-names.sh` finds nothing
- [ ] New behaviour has a test; new commands, keys and settings are in `docs/commands.md`
- [ ] A new or newer package is in `THIRD-PARTY.md`
- [ ] It is my own work, or comes under a licence that fits and is named in `NOTICE`. Nothing in it is
      copied from another editor or made to look or read like one (see `CONTRIBUTING.md`)
