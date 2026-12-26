{
  description = "Codr local Rust interview workspace";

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
    }:
    let
      inherit (nixpkgs) lib;
      systems = [
        "aarch64-darwin"
        "aarch64-linux"
        "x86_64-linux"
      ];
      forEachSystem =
        f:
        lib.genAttrs systems (
          system:
          let
            pkgs = nixpkgs.legacyPackages.${system};
            rust = (rust-overlay.lib.mkRustBin { } pkgs).stable.latest.minimal.override {
              extensions = [
                "clippy"
                "rustfmt"
              ];
              targets = [ "wasm32-unknown-unknown" ];
            };
          in
          f { inherit pkgs rust system; }
        );
    in
    {
      packages = forEachSystem (
        { pkgs, rust, ... }:
        let
          playgroundPath = lib.makeBinPath [
            rust
            pkgs.stdenv.cc
          ];
        in
        {
          default = pkgs.stdenv.mkDerivation {
            pname = "codr";
            version = (lib.importTOML ./Cargo.toml).workspace.package.version;
            src = lib.fileset.toSource {
              root = ./.;
              fileset = lib.fileset.unions [
                ./Cargo.toml
                ./Cargo.lock
                ./crates
                ./package.json
                ./package-lock.json
                ./assets
              ];
            };

            nativeBuildInputs = [
              rust
              pkgs.rustPlatform.cargoSetupHook
              pkgs.nodejs_24
              pkgs.importNpmLock.npmConfigHook
              pkgs.makeWrapper
            ];
            cargoDeps = pkgs.rustPlatform.importCargoLock { lockFile = ./Cargo.lock; };
            npmDeps = pkgs.importNpmLock { npmRoot = ./.; };
            CARGO_NET_OFFLINE = "true";

            buildPhase = ''
              runHook preBuild
              cargo run --locked --release -p xtask
              runHook postBuild
            '';

            doCheck = true;
            checkPhase = ''
              runHook preCheck
              cargo test --locked --release
              runHook postCheck
            '';

            installPhase = ''
              runHook preInstall
              mkdir -p "$out/bin" "$out/libexec/codr"
              cp -R target/release/{server,site} "$out/libexec/codr/"
              cp target/release/bridge "$out/bin/codr-bridge"
              # The playground launches rustc, rustfmt and the native linker by name.
              makeWrapper "$out/libexec/codr/server" "$out/bin/codr" \
                --set CODR_BRIDGE "$out/bin/codr-bridge" \
                --prefix PATH : "${playgroundPath}" \
                ${lib.optionalString pkgs.stdenv.hostPlatform.isDarwin ''--set SDKROOT "$SDKROOT"''}
              runHook postInstall
            '';
            meta.mainProgram = "codr";
          };
        }
      );

      checks = forEachSystem (
        { system, ... }: {
          inherit (self.packages.${system}) default;
        }
      );

      devShells = forEachSystem (
        { pkgs, rust, ... }:
        {
          default = pkgs.mkShell {
            packages = [
              rust
              pkgs.nodejs_24
              pkgs.git
            ];
          };
        }
      );
    };
}
