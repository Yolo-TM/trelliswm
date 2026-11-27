# Throwaway Plasma 6 test VM for kwin-fractal. Built from the same <nixpkgs>
# channel as the host, so KWin is the exact version the plugin was built for.
# Nothing here touches /etc/nixos or the host session. Build and start: vm/run.sh
{ config, lib, pkgs, modulesPath, ... }:

{
  imports = [
    "${modulesPath}/virtualisation/qemu-vm.nix"
    ../nix/module.nix # installed the same way as on a real system
  ];
  programs.kwin-fractal.enable = true;

  system.stateVersion = lib.trivial.release;
  nixpkgs.config.allowUnfree = true; # the plugin's license is non-commercial
  networking.hostName = "fractal-vm";

  virtualisation = {
    memorySize = 8192;
    cores = 6;
    diskSize = 8192;
    diskImage = "./vm/fractal-test.qcow2"; # relative to where vm/run.sh starts qemu; delete to reset
    # GPU acceleration (virgl) and two outputs for multi-monitor tests.
    qemu.options = [
      "-vga none"
      "-device virtio-vga-gl,max_outputs=2,xres=1600,yres=1000"
      "-display gtk,gl=on,show-cursor=on"
      "-device virtio-multitouch-pci" # a touchscreen, for touch gesture tests
      "-qmp unix:${toString ../.}/vm/qmp.sock,server=on,wait=off" # vm/pointer.sh: exact pointer input
    ];
    # The repo, so a host build in ./build can be loaded by a nested KWin (vm/nested.sh).
    sharedDirectories.src = {
      source = toString ../.;
      target = "/mnt/src";
    };
    forwardPorts = [ { from = "host"; host.port = 2222; guest.port = 22; } ];
  };

  services.xserver.enable = true;
  services.desktopManager.plasma6.enable = true;
  services.displayManager = {
    sddm = { enable = true; wayland.enable = true; };
    autoLogin = { enable = true; user = "test"; };
    defaultSession = "plasma";
  };
  services.orca.enable = false;
  services.speechd.enable = false;

  # Same uid as the host user, so files in /mnt/src stay writable.
  users.users.test = {
    isNormalUser = true;
    uid = 1811;
    password = "test";
    extraGroups = [ "wheel" "ydotool" ];
    openssh.authorizedKeys.keyFiles = [ ./id_ed25519.pub ];
  };
  security.sudo.wheelNeedsPassword = false;
  # The plugin's debug log (journalctl --user -t kwin_wayland).
  environment.sessionVariables.QT_LOGGING_RULES = "kwin_effect_fractal.debug=true";
  services.openssh.enable = true;
  programs.ydotool.enable = true; # synthetic pointer input for drag tests

  environment.systemPackages = with pkgs.kdePackages; [
    konsole
    dolphin
    kate
    kcalc
    gwenview
    qttools # qdbus6
    knewstuff # System Settings ▸ Desktop Effects needs its QML module
    pkgs.jq
  ];

  # System-wide KDE defaults (/etc/xdg): enable the plugin, turn off KWin's own
  # edge tiling and maximize so they don't fight docking, and never lock.
  environment.etc."xdg/kwinrc".text = ''
    [Plugins]
    kwin_effect_fractalEnabled=true

    [Windows]
    ElectricBorderMaximize=false
    ElectricBorderTiling=false
  '';
  environment.etc."xdg/kscreenlockerrc".text = ''
    [Daemon]
    Autolock=false
    LockOnResume=false
  '';
}
