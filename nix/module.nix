# NixOS module: installs the kwin-fractal effect, built against this system's own KWin.
#
#   imports = [ /data/falcon/development/trelliswm/nix/module.nix ];
#   programs.kwin-fractal.enable = true;
#
# This only installs it. Turn it on in System Settings ▸ Window Management ▸ Desktop Effects ▸
# Fractal (or with `enableByDefault`). The package is marked unfree (non-commercial license), so
# `nixpkgs.config.allowUnfree` (or an allowUnfreePredicate for "kwin-effect-fractal") is needed.
{ config, lib, pkgs, ... }:

let
  cfg = config.programs.kwin-fractal;
in
{
  options.programs.kwin-fractal = {
    enable = lib.mkEnableOption "kwin-fractal, nested docking with a zoomable camera for KWin";
    enableByDefault = lib.mkOption {
      type = lib.types.bool;
      default = false;
      description = ''
        Turn the effect on for users who haven't decided themselves (a system-wide default in
        /etc/xdg/kwinrc; System Settings still overrides it per user).
      '';
    };
  };

  config = lib.mkIf cfg.enable {
    # Built from the same nixpkgs as the system's KWin: effect plugins must match it exactly.
    environment.systemPackages = [ (pkgs.callPackage ./package.nix { }) ];
    environment.etc."xdg/kwinrc" = lib.mkIf cfg.enableByDefault {
      text = ''
        [Plugins]
        kwin_effect_fractalEnabled=true
      '';
    };
  };
}
