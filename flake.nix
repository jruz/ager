{
  description = "DevShell";

  inputs = {
    nixpkgs.url = "github:nixos/nixpkgs?ref=nixos-25.11";
    rust-overlay.url = "github:oxalica/rust-overlay";
    flake-utils.url = "github:numtide/flake-utils";
  };

  outputs = { nixpkgs, rust-overlay, flake-utils, ... }:
    flake-utils.lib.eachDefaultSystem (system:
      let
        overlays = [ (import rust-overlay) ];
        pkgs = import nixpkgs { inherit system overlays; };
        rustToolchain = builtins.fromTOML (builtins.readFile ./rust-toolchain.toml);
        rustVersion = rustToolchain.toolchain.channel;
        rust = pkgs.rust-bin.fromRustupToolchainFile ./rust-toolchain.toml;

        headlessShellRevision =
          pkgs.playwright-driver.browsersJSON."chromium-headless-shell".revision;
        headlessShellDir =
          pkgs.playwright-driver.browsers.passthru.entries."chromium_headless_shell-${headlessShellRevision}";
        headlessShellSubdir =
          builtins.head (builtins.attrNames (builtins.readDir headlessShellDir));
        headlessShellBin =
          "${headlessShellDir}/${headlessShellSubdir}/headless_shell";

        commonPackages = with pkgs; [
          bun
          cargo-edit
          cargo-nextest
          cargo-outdated
          cargo-watch
          just
          mermaid-cli
          rust
          woodpecker-cli
        ];
        darwinPackages = with pkgs; [ libiconv ];
        linuxPackages = with pkgs; [ glibc glibcLocales ];
        platformPackages =
          if pkgs.stdenv.isDarwin then
            commonPackages ++ darwinPackages
          else
            commonPackages ++ linuxPackages;
      in
      {
        devShells.default = pkgs.mkShell {
          buildInputs = platformPackages;

          shellHook = ''
            export PLAYWRIGHT_BROWSERS_PATH=${pkgs.playwright-driver.browsers}
            export PLAYWRIGHT_SKIP_VALIDATE_HOST_REQUIREMENTS=true
            export PUPPETEER_EXECUTABLE_PATH=${headlessShellBin}
            echo ""
            echo "  Rust Development Shell"
            echo "  ───────────────────────────"
            echo "  Rust:        ${rustVersion}"
            echo "  Nextest:     ${pkgs.cargo-nextest.version}"
            echo "  Woodpecker:  ${pkgs.woodpecker-cli.version}"
            echo ""
          '' + pkgs.lib.optionalString pkgs.stdenv.isLinux ''
            export LOCALE_ARCHIVE="${pkgs.glibcLocales}/lib/locale/locale-archive"
          '';
        };
      });
}
