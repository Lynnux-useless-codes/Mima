{
  description = "Mima — local game translation suite (Rust + GPUI)";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    flake-utils.url = "github:numtide/flake-utils";
  };

  outputs = { self, nixpkgs, flake-utils }:
    flake-utils.lib.eachDefaultSystem (system:
      let
        pkgs = nixpkgs.legacyPackages.${system};
        # libraries GPUI needs at runtime/link time on Linux
        runtimeLibs = with pkgs; [
          libxkbcommon
          wayland
          libxcb
          libX11
          libxcursor
          libxrandr
          libxi
          vulkan-loader
          libGL
          mesa
          openssl
        ];
      in
      {
        devShells.default = pkgs.mkShell {
          packages = with pkgs; [
            rustc
            cargo
            rustfmt
            clippy
            pkg-config
            vulkan-headers
            gtk3
            dconf
          ] ++ runtimeLibs;

          shellHook = ''
            export LD_LIBRARY_PATH="${pkgs.lib.makeLibraryPath runtimeLibs}:$LD_LIBRARY_PATH"
          '';
        };
      });
}
