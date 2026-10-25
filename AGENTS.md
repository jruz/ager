# ager

CLI tool for managing age-encrypted files in a git repo.

## Commands

- `ager init` — initialize ager in a repo (creates `ager.yaml`, `.gitignore` entries)
- `ager encrypt` — encrypt entries listed in `ager.yaml`, update `ager-lock.yaml`
- `ager decrypt` — decrypt `.age` files back to plaintext, update `ager-lock.yaml`
- `ager status` — show table of entry states (decrypted, encrypted, gitignored)

## Project Structure

- `src/` — Rust source, one module per file, `mod.rs` only has exports
- `tests/integration.rs` — integration tests using `assert_cmd` + `tempfile`
- `specs/` — mermaid diagrams (`.mmd`)
- `scripts/` — TypeScript scripts run with `bun`

## Stack

- Rust edition 2024, toolchain pinned in `rust-toolchain.toml`
- `age` for encryption, `clap` (derive) for CLI, `serde_yaml` for config
- `sha2` for lockfile hashes, `comfy-table` for status output
- `thiserror` for error enums

## Development

- `just check` — tooling and static checks
- `just test` — run tests with `cargo nextest`
- `just fix` — auto-fix fmt + clippy
- `just run <args>` — run the binary

## Documentation

- Use friendly, plain language in docs and CLI messages.
- Keep the README focused on essential usage.
- Explain errors with a clear next step.
- State which file a destructive action overwrites or deletes.
- Keep unrelated wording changes in a separate commit.

## Lints

- Strict clippy: pedantic, nursery, restriction all denied

## Config Files

- `ager.yaml` — project config with `identity` (optional) and `entries` fields
- `ager-lock.yaml` — lockfile with SHA256 hashes (gitignored)
