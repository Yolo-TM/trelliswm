# Builds the KWin effect against the KWin from the same nixpkgs, so the ABI matches.
{
  lib,
  stdenv,
  cmake,
  ninja,
  corrosion,
  rustPlatform,
  cargo,
  rustc,
  kdePackages,
  wayland,
  libepoxy,
  libdrm,
}:

let
  root = ../.;
in
stdenv.mkDerivation {
  pname = "kwin-effect-fractal";
  version = "0.1.0";

  src = lib.fileset.toSource {
    inherit root;
    fileset = lib.fileset.unions [
      (root + "/CMakeLists.txt")
      (root + "/src")
      (root + "/core/Cargo.toml")
      (root + "/core/Cargo.lock")
      (root + "/core/build.rs")
      (root + "/core/src")
      (root + "/LICENSES")
    ];
  };

  cargoRoot = "core";
  cargoDeps = rustPlatform.importCargoLock { lockFile = ../core/Cargo.lock; };

  nativeBuildInputs = [
    cmake
    ninja
    corrosion
    rustPlatform.cargoSetupHook
    cargo
    rustc
    kdePackages.extra-cmake-modules
  ];

  buildInputs = [
    kdePackages.kwin
    kdePackages.qtbase
    kdePackages.qtdeclarative
    kdePackages.kconfig
    kdePackages.kcoreaddons
    kdePackages.kwindowsystem
    kdePackages.kglobalaccel
    kdePackages.kcmutils
    kdePackages.kstatusnotifieritem
    wayland
    libepoxy
    libdrm
  ];

  dontWrapQtApps = true;

  meta = {
    description = "Nested docking with a zoomable camera for KWin (private build)";
    license = lib.licenses.unfree; # LicenseRef-Danfessler-NonCommercial-1.0
    platforms = lib.platforms.linux;
  };
}
