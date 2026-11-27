# Dev shell: everything needed to build the plugin and run the Rust tests.
#   nix-shell --run 'cmake -B build -G Ninja && cmake --build build'
{ pkgs ? import <nixpkgs> { config.allowUnfree = true; } }:

let
  pkg = pkgs.callPackage ./nix/package.nix { };
in
pkgs.mkShell {
  inputsFrom = [ pkg ];
  packages = with pkgs; [
    rust-analyzer
    clippy
    rustfmt
    clang-tools
    gdb
  ];
}
