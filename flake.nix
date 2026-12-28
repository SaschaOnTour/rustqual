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

      # ridx looks for its compiler where rustup keeps toolchains. Without
      # rustup, a toolchains directory of our own points at the Nix one; only
      # ridx is told about it, so a rustup in the shell keeps its own home.
      ridxRustup = pkgs.linkFarm "ridx-rustup-home" [
        { name = "toolchains/${rustVersion}-x86_64-unknown-linux-gnu"; path = rust; }
      ];

      ridx = pkgs.stdenv.mkDerivation {
        pname = "ridx";
        version = ridxVersion;
        src = pkgs.fetchurl {
          url = "https://github.com/alex09x/rust-intelligence/releases/download/v${ridxVersion}/ridx-x86_64-unknown-linux-gnu.tar.gz";
          sha256 = "abf29c41d2276a294f8791c12615526f4f873cdb800306869adc9c66b3153f17";
        };
        nativeBuildInputs = [ pkgs.autoPatchelfHook pkgs.makeWrapper ];
        buildInputs = [ rust pkgs.stdenv.cc.cc.lib ];
        installPhase = ''
          install -Dm755 ridx ridx-driver -t $out/bin
          wrapProgram $out/bin/ridx --set RUSTUP_HOME ${ridxRustup}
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

        shellHook = ''
          export LLVM_COV=${rust}/lib/rustlib/x86_64-unknown-linux-gnu/bin/llvm-cov
          export LLVM_PROFDATA=${rust}/lib/rustlib/x86_64-unknown-linux-gnu/bin/llvm-profdata
        '';
      };
    };
}
