# ──────────────── ALIASES

check:
    just sandbox-check
    just rust-check
    just nix-check
    just nu-check
    just mermaid-check
    just woodpecker-check

test:
    just rust-test

run *ARGS='':
    just rust-run {{ARGS}}

watch:
    just rust-watch

fix:
    just rust-fix
    just nix-fix
    just nu-fix

install:
    sandbox cargo install \
        --path . \
        --locked \
        --force \
        --root target/dist
    install \
        --directory \
        --mode=755 \
        "$HOME/.cargo/bin"
    install \
        --mode=755 \
        target/dist/bin/* \
        "$HOME/.cargo/bin"

# ──────────────── RUST

rust-build:
    sandbox cargo build --all-targets

rust-cargo-check:
    sandbox cargo check --all-targets

rust-check:
    just rust-cargo-check
    just rust-fmt-check
    just rust-clippy-check
    just rust-machete

rust-machete:
    sandbox cargo machete --with-metadata

rust-clippy-check *ARGS='':
    sandbox cargo clippy --all-targets {{ARGS}}

rust-clippy-fix *ARGS='':
    sandbox cargo clippy \
        --fix \
        --all-targets \
        --allow-dirty \
        {{ARGS}}

rust-fix:
    just rust-fmt-fix
    just rust-clippy-fix

rust-fmt-check:
    sandbox cargo fmt --all -- --check

rust-fmt-fix:
    sandbox cargo fmt --all

rust-outdated:
    sandbox cargo outdated

rust-run *ARGS='':
    sandbox cargo run -- {{ARGS}}

rust-test *FILTER='':
    sandbox cargo nextest run \
        --no-tests=pass \
        {{FILTER}}

rust-watch:
    sandbox cargo watch --exec run

rust-upgrade:
    sandbox cargo upgrade --incompatible
    sandbox cargo update

# ──────────────── NIX

nix-check:
    fd \
        --extension nix \
        --exec nixfmt --check
    statix check .
    deadnix --fail .

nix-fix:
    fd \
        --extension nix \
        --exec nixfmt
    statix fix .
    deadnix --edit .

# ──────────────── NUSHELL

nu-check:
    #!/usr/bin/env nu
    (^fd --absolute-path --extension nu
        --exec nu --commands 'nu-check --debug {} | ignore')
    ^nu-lint --config nu-lint.toml

nu-fix:
    nu-lint \
        --config nu-lint.toml \
        --fix

# ──────────────── MERMAID

mermaid-check:
  #!/usr/bin/env nu
  let config = "/tmp/puppeteer-config.json"
  {
      executablePath: $env.PUPPETEER_EXECUTABLE_PATH,
      args: ["--no-sandbox"]
  } | to json | save --force $config
  glob specs/**/*.mmd | each { |f|
      print $"[(ansi blue)INFO(ansi reset)] Checking ($f)"
      (^mmdc --input $f --output /tmp/mermaid-check.svg
          --puppeteerConfigFile $config)
  }
  print $"[(ansi green)OK(ansi reset)] Mermaid diagrams are valid"

mermaid-preview:
    sandbox bun run scripts/mermaid-preview.ts

# ──────────────── RELEASE

release-build TARGET:
    nu scripts/release-build.nu {{ TARGET }}

release-build-all:
    nu scripts/release-build.nu all

release-upload TAG:
    sandbox bun scripts/release-upload.ts {{ TAG }}

release-bump VERSION:
    nu scripts/release-bump.nu {{ VERSION }}

release-delete TAG:
    git tag --delete {{ TAG }}
    sandbox bun scripts/release-delete.ts {{ TAG }}

# ──────────────── SANDBOX

[positional-arguments]
sandbox-check *EXTRA_ALLOWED:
    just sandbox-isolation-check
    just sandbox-allowlist-check "$@"
    just sandbox-tmp-check
    just sandbox-args-check

sandbox-isolation-check:
    sandbox bun scripts/sandbox-isolation-check.ts

[positional-arguments]
sandbox-allowlist-check *EXTRA_ALLOWED:
    sandbox nu scripts/sandbox-isolation-check.nu "$@"

sandbox-tmp-check:
    nu scripts/sandbox-tmp-check.nu

sandbox-args-check:
    nu scripts/sandbox-args-check.nu

# ──────────────── WOODPECKER

woodpecker-check:
    woodpecker-cli lint \
        --strict \
        .woodpecker/
