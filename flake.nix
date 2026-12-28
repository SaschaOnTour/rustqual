{
  description = "rustqual development shell: Rust, the test tools and ridx for the SCIP index";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs = { nixpkgs, rust-overlay, ... }:
    let
      system = "x86_64-linux";
      pkgs = import nixpkgs {
        inherit system;
        overlays = [ rust-overlay.overlays.default ];
      };

      # ridx-driver links to the libraries of exactly this compiler (the
      # `rust-version` file in the ridx archive). Keep it in step with
      # `ridxVersion`.
      rustVersion = "1.100.0";
      rust = pkgs.rust-bin.stable.${rustVersion}.minimal.override {
        extensions = [ "rustfmt" "clippy" "rust-src" "llvm-tools-preview" ];
      };

      # The same release and checksum as in .github/workflows/ci.yml and
      # release.yml.
      ridxVersion = "0.6.1";
      ridx = pkgs.stdenv.mkDerivation {
        pname = "ridx";
        version = ridxVersion;
        src = pkgs.fetchurl {
          url = "https://github.com/alex09x/rust-intelligence/releases/download/v${ridxVersion}/ridx-x86_64-unknown-linux-gnu.tar.gz";
          sha256 = "abf29c41d2276a294f8791c12615526f4f873cdb800306869adc9c66b3153f17";
        };
        nativeBuildInputs = [ pkgs.autoPatchelfHook ];
        buildInputs = [ rust pkgs.stdenv.cc.cc.lib ];
        installPhase = ''
          install -Dm755 ridx ridx-driver -t $out/bin
        '';
      };
    in
    {
      devShells.${system}.default = pkgs.mkShell {
        packages = [
          rust
          ridx
          pkgs.cargo-nextest
          pkgs.cargo-llvm-cov
          pkgs.rust-analyzer
        ];

        # ridx looks for its compiler where rustup keeps toolchains. Without
        # rustup, a toolchains directory of our own points at the Nix one.
        shellHook = ''
          ridx_rustup="''${XDG_CACHE_HOME:-$HOME/.cache}/rustqual/rustup"
          mkdir -p "$ridx_rustup/toolchains"
          ln -sfn ${rust} "$ridx_rustup/toolchains/${rustVersion}-x86_64-unknown-linux-gnu"
          export RUSTUP_HOME="$ridx_rustup"
          export LLVM_COV=${rust}/lib/rustlib/x86_64-unknown-linux-gnu/bin/llvm-cov
          export LLVM_PROFDATA=${rust}/lib/rustlib/x86_64-unknown-linux-gnu/bin/llvm-profdata
        '';
      };
    };
}
