{
  description = "LoomenDesigner - real-time node-based visual programming";
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/ac588ef1c914865dad517b337ea0eb9694a4021c";
  outputs = { self, nixpkgs }:
    let
      systems = [ "x86_64-linux" "aarch64-linux" ];
      each = f: nixpkgs.lib.genAttrs systems (s: f nixpkgs.legacyPackages.${s});
      libs = p: with p; [ alsa-lib vulkan-loader libGL wayland libxkbcommon libx11 libxcursor libxi libxrandr libxcb ];
    in {
      devShells = each (pkgs: {
        default = pkgs.mkShell {
          nativeBuildInputs = [ pkgs.pkg-config pkgs.cargo pkgs.rustc pkgs.clippy pkgs.rustfmt ];
          buildInputs = libs pkgs;
          LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath (libs pkgs);
        };
      });
      packages = each (pkgs: {
        default = pkgs.rustPlatform.buildRustPackage {
          pname = "loomendesigner";
          version = pkgs.lib.fileContents ./VERSION;
          src = self;
          cargoLock.lockFile = ./Cargo.lock;
          nativeBuildInputs = [ pkgs.pkg-config pkgs.makeWrapper ];
          buildInputs = libs pkgs;
          doCheck = false; # the tests need a GPU
          postInstall = ''
            install -Dm644 assets/loomendesigner.desktop -t $out/share/applications
            install -Dm644 assets/icon-loomen.png $out/share/icons/hicolor/256x256/apps/loomendesigner.png
            install -Dm644 assets/icon-loomen.svg $out/share/icons/hicolor/scalable/apps/loomendesigner.svg
            wrapProgram $out/bin/loomendesigner \
              --prefix LD_LIBRARY_PATH : ${pkgs.lib.makeLibraryPath (libs pkgs)} \
              --prefix PATH : ${pkgs.ffmpeg}/bin
          '';
        };
      });
    };
}
