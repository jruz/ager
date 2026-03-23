# ---------------- ALIASES

check:
    just rust-check
    just mermaid-check
    just woodpecker-check

test:
    just rust-test

run:
    just rust-run

watch:
    just rust-watch

fix:
    just rust-fix

install:
    just rust-install

# ---------------- RUST

rust-build:
    cargo build --all-targets

rust-cargo-check:
    cargo check --all-targets

rust-check:
    just rust-cargo-check
    just rust-fmt-check
    just rust-clippy
    just rust-test

rust-clippy *ARGS='':
    cargo clippy --all-targets {{ARGS}}

rust-clippy-fix *ARGS='':
    cargo clippy \
        --fix \
        --all-targets \
        --allow-dirty \
        {{ARGS}}

rust-fix:
    just rust-fmt-fix
    just rust-clippy-fix

rust-fmt-check:
    cargo fmt --all -- --check

rust-fmt-fix:
    cargo fmt --all

rust-install:
    cargo install --path . --force

rust-outdated:
    cargo outdated

rust-run *ARGS='':
    cargo run -- {{ARGS}}

rust-test *FILTER='':
    cargo nextest run \
        --no-tests=pass \
        {{FILTER}}

rust-watch:
    cargo watch --exec run

rust-upgrade:
    cargo upgrade --incompatible
    cargo update

# ---------------- MERMAID

mermaid-check:
  #!/usr/bin/env nu
  glob specs/**/*.mmd | each { |f|
      print $"[(ansi blue)INFO(ansi reset)] Checking ($f)"
      ^mmdc --input $f --output /tmp/mermaid-check.svg
  }
  print $"[(ansi green)OK(ansi reset)] Mermaid diagrams are valid"

mermaid-preview:
    bun run scripts/mermaid-preview.ts

# ---------------- WOODPECKER

woodpecker-check:
    woodpecker-cli lint \
        --strict \
        .woodpecker/
