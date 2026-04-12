# ──────────────── ALIASES

check:
    just rust-check
    just nix-check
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
    just nix-fix

install:
    just rust-install

# ──────────────── RUST

rust-build:
    sandbox cargo build --all-targets

rust-cargo-check:
    sandbox cargo check --all-targets

rust-check:
    just rust-cargo-check
    just rust-fmt-check
    just rust-clippy
    just rust-test

rust-clippy *ARGS='':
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

rust-install:
    sandbox cargo install --path . --force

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

release-build OS ARCH:
    docker run --rm \
        --volume {{ justfile_directory() }}:/work \
        --workdir /work \
        --env REVISION={{ env("REVISION") }} \
        ghcr.io/rust-cross/cargo-zigbuild:0.21.4 \
        scripts/release-build.sh {{ OS }} {{ ARCH }}

release-upload TAG:
    bun scripts/release-upload.ts {{ TAG }}

release-bump VERSION:
    nu scripts/release-bump.nu {{ VERSION }}

release-delete TAG:
    bun scripts/release-delete.ts {{ TAG }}

# ──────────────── SANDBOX

sandbox-test:
    sandbox bun scripts/sandbox-test.ts

# ──────────────── WOODPECKER

woodpecker-check:
    woodpecker-cli lint \
        --strict \
        .woodpecker/
