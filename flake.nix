{
  inputs.rust-overlay = {
    url = "github:oxalica/rust-overlay";
    inputs.nixpkgs.follows = "nixpkgs";
  };

  outputs =
    {
      self,
      nixpkgs,
      flake-utils,
      rust-overlay,
    }:
    flake-utils.lib.eachSystem nixpkgs.lib.systems.flakeExposed (
      system:
      let
        pkgs = import nixpkgs { inherit system; };
        rustBin = (pkgs.extend rust-overlay.overlays.default).rust-bin;
        rust = rustBin.nightly."2026-08-21".minimal;
        kani = pkgs.stdenv.mkDerivation rec {
          pname = "kani";
          version = "0.68.0";
          src =
            let
              downloads = "https://github.com/model-checking/kani/releases";
              archive = "kani-${version}-x86_64-unknown-linux-gnu.tar.gz";
            in
            pkgs.fetchurl {
              url = "${downloads}/download/kani-${version}/${archive}";
              hash = "sha256-MuK0hNc+3gu/ZKLPCHnEJZQiSX2K7E7mfUSN6a54Q9M=";
            };
          nativeBuildInputs = [ pkgs.autoPatchelfHook ];
          buildInputs = [
            pkgs.stdenv.cc.cc.lib
            rust
          ];
          dontBuild = true;
          dontStrip = true;

          installPhase = ''
            runHook preInstall
            mkdir -p "$out"
            cp -r . "$out/"
            # The release driver finds compiler resources and Cargo from bin/.
            ln -s ${rust} "$out/toolchain"
            ln -s kani-driver "$out/bin/cargo-kani"
            runHook postInstall
          '';
        };
      in
      {
        devShells = {
          default = pkgs.mkShell {
            buildInputs = [
              pkgs.rustc
              pkgs.lld
              pkgs.rustfmt
              pkgs.clippy
              pkgs.cargo
              pkgs.wasm-pack

              pkgs.python3
              pkgs.ruff
              pkgs.uv
              pkgs.just
              pkgs.watchexec
            ];
          };
        }
        // pkgs.lib.optionalAttrs (system == "x86_64-linux") {
          verification = pkgs.mkShell {
            packages = [
              kani
              rust
            ];
          };
        };
      }
      // pkgs.lib.optionalAttrs (system == "x86_64-linux") {
        packages.kani = kani;
      }
    );
}
