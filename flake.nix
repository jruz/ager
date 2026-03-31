{
  description = "CLI tool for managing age-encrypted files in a git repo";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs =
    {
      self,
      nixpkgs,
      rust-overlay,
      ...
    }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
        "x86_64-darwin"
        "aarch64-darwin"
      ];
      forAllSystems =
        f:
        nixpkgs.lib.genAttrs systems (
          system:
          f {
            pkgs = import nixpkgs {
              inherit system;
              overlays = [ rust-overlay.overlays.default ];
            };
          }
        );
      cargoToml = builtins.fromTOML (builtins.readFile ./Cargo.toml);
      revision = self.rev or "dirty";
    in
    {
      packages = forAllSystems (
        { pkgs }:
        {
          default = pkgs.rustPlatform.buildRustPackage {
            pname = cargoToml.package.name;
            inherit (cargoToml.package) version;
            src = ./.;
            cargoLock.lockFile = ./Cargo.lock;
            REVISION = revision;
            CARGO_HOME = "$TMPDIR";
            doCheck = false;
            buildInputs = pkgs.lib.optionals pkgs.stdenv.isDarwin [ pkgs.libiconv ];
          };
        }
      );

      devShells = forAllSystems (
        { pkgs }:
        let
          rust = pkgs.rust-bin.fromRustupToolchainFile ./rust-toolchain.toml;
          rustToolchain = builtins.fromTOML (builtins.readFile ./rust-toolchain.toml);
          rustVersion = rustToolchain.toolchain.channel;

          headlessShellRevision = pkgs.playwright-driver.browsersJSON."chromium-headless-shell".revision;
          headlessShellDir =
            pkgs.playwright-driver.browsers.passthru.entries."chromium_headless_shell-${headlessShellRevision}";
          headlessShellSubdir = builtins.head (builtins.attrNames (builtins.readDir headlessShellDir));
          headlessShellFiles = builtins.attrNames (
            builtins.readDir "${headlessShellDir}/${headlessShellSubdir}"
          );
          headlessShellName = builtins.head (
            builtins.filter (
              f: builtins.match "(headless_shell|chrome-headless-shell)" f != null
            ) headlessShellFiles
          );
          headlessShellBin = "${headlessShellDir}/${headlessShellSubdir}/${headlessShellName}";

          sandboxPath = pkgs.lib.makeBinPath [
            rust
            pkgs.bash
            pkgs.bun
            pkgs.cargo-edit
            pkgs.cargo-nextest
            pkgs.cargo-outdated
            pkgs.cargo-watch
            pkgs.coreutils
            pkgs.findutils
            pkgs.git
            pkgs.gnugrep
            pkgs.gnused
            pkgs.just
            pkgs.mermaid-cli
            pkgs.nushell
            pkgs.stdenv.cc
            pkgs.woodpecker-cli
          ];

          sandbox = pkgs.writeShellScriptBin "sandbox" ''
            SELF_DIR="$(dirname "$(readlink -f "$0")")"
            SANDBOX_CMD="''${@:-$SHELL}"
            exec ${pkgs.bubblewrap}/bin/bwrap \
              --unshare-user --unshare-ipc --unshare-uts --unshare-cgroup \
              --share-net \
              --die-with-parent \
              --ro-bind /nix /nix \
              --ro-bind /etc/resolv.conf /etc/resolv.conf \
              --ro-bind-try /etc/ssl /etc/ssl \
              --ro-bind-try /etc/static /etc/static \
              --ro-bind-try /etc/nix /etc/nix \
              --ro-bind-try /run/current-system/sw /run/current-system/sw \
              --symlink ${pkgs.coreutils}/bin/env /usr/bin/env \
              --symlink ${pkgs.bash}/bin/bash /bin/sh \
              --tmpfs "$HOME" \
              --bind "$(pwd)" "$(pwd)" \
              --bind /tmp /tmp \
              --bind-try "$HOME/.bun" "$HOME/.bun" \
              --bind-try "$HOME/.cargo" "$HOME/.cargo" \
              --ro-bind-try "$HOME/.gitconfig" "$HOME/.gitconfig" \
              --ro-bind-try "$HOME/.ssh/known_hosts" "$HOME/.ssh/known_hosts" \
              --setenv PATH "${sandboxPath}:$SELF_DIR" \
              --setenv HOME "$HOME" \
              --setenv REVISION "''${REVISION:-dev}" \
              --setenv PLAYWRIGHT_BROWSERS_PATH "${pkgs.playwright-driver.browsers}" \
              --setenv PLAYWRIGHT_SKIP_VALIDATE_HOST_REQUIREMENTS "true" \
              --setenv PUPPETEER_EXECUTABLE_PATH "${headlessShellBin}" \
              --dev /dev \
              --proc /proc \
              $SANDBOX_CMD
          '';

          defaultPackages =
            with pkgs;
            [
              deadnix
              fd
              just
              mermaid-cli
              nixfmt
              nushell
              sandbox
              statix
              woodpecker-cli
            ]
            ++ pkgs.lib.optionals pkgs.stdenv.isLinux [
              glibc
              glibcLocales
            ];
        in
        {
          default = pkgs.mkShell {
            buildInputs = defaultPackages;

            shellHook = ''
              export PLAYWRIGHT_BROWSERS_PATH=${pkgs.playwright-driver.browsers}
              export PLAYWRIGHT_SKIP_VALIDATE_HOST_REQUIREMENTS=true
              export PUPPETEER_EXECUTABLE_PATH=${headlessShellBin}
              echo ""
              echo "  ${cargoToml.package.name} Development Shell"
              echo "  ───────────────────────────"
              echo "  rust         ${rustVersion} (sandbox)"
              echo "  bun          ${pkgs.bun.version} (sandbox)"
              echo ""
            ''
            + pkgs.lib.optionalString pkgs.stdenv.isLinux ''
              export LOCALE_ARCHIVE="${pkgs.glibcLocales}/lib/locale/locale-archive"
            '';
          };
        }
      );
    };
}
