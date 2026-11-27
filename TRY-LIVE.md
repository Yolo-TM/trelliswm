# Trying kwin-fractal on your own Plasma session

Everything so far ran in the test VM. These steps put it on the real system. Nothing here is
permanent: turning the effect off floats every window back onto a normal desktop, and removing
the two lines below uninstalls it.

## 1. Install (NixOS)

In `/etc/nixos/hosts/falcon/default.nix`, add the module and switch it on:

```nix
  imports = [
    # …the existing imports…
    /data/falcon/development/trelliswm/nix/module.nix
  ];
  programs.kwin-fractal.enable = true;
```

Then `sudo nixos-rebuild switch`. (`nixpkgs.config.allowUnfree = true` is already set in
`modules/nix.nix`; the package is marked unfree because of Trellis' non-commercial license.)

The plugin is built from the same nixpkgs as the system's KWin, which it must match exactly. A
later `nixos-rebuild` after a channel update rebuilds it too.

**Or straight from GitHub:** `nixos-rebuild` fetches the repository and builds the plugin
locally, no flakes and no local clone needed:

```nix
let
  kwin-fractal = builtins.fetchGit {
    url = "git@github.com:<you>/<repo>.git";
    ref = "main";
    # rev = "…";  # optional: pin a commit; without it, each rebuild fetches the latest main
  };
in
{
  imports = [ "${kwin-fractal}/nix/module.nix" ];
  programs.kwin-fractal.enable = true;
}
```

`sudo nixos-rebuild` evaluates as root, so for a private repository root needs access to it: an
SSH key in `/root/.ssh` that GitHub accepts (e.g. a read-only deploy key for the repo). The
Trellis submodule isn't fetched and isn't needed for the build.

## 2. Turn it on

Log out and back in once (KWin only discovers new effects when it starts), then either:

- **System Settings ▸ Window Management ▸ Desktop Effects**, search "Fractal", tick it, Apply; or
- in a terminal:
  ```sh
  kwriteconfig6 --file kwinrc --group Plugins --key kwin_effect_fractalEnabled true
  busctl --user call org.kde.KWin /Effects org.kde.kwin.Effects loadEffect s kwin_effect_fractal
  ```

Open windows dock right away. [USAGE.md](USAGE.md) lists every shortcut, drag, gesture and menu.

## 3. Ways out (from mild to drastic)

| If… | Do |
|---|---|
| The layout is in the way | **Ctrl+Alt+Shift+F** (or tray ▸ Float All Windows): back to a normal desktop, the effect stays on |
| One app shouldn't be arranged | Tray ▸ **Don't Arrange ‹app›** |
| You want it off | Untick Fractal in Desktop Effects, or `busctl --user call org.kde.KWin /Effects org.kde.kwin.Effects unloadEffect s kwin_effect_fractal`. Windows float back on screen |
| The session is unusable | Switch to a text console (**Ctrl+Alt+F3**), log in, run `kwriteconfig6 --file kwinrc --group Plugins --key kwin_effect_fractalEnabled false`, then go back (**Ctrl+Alt+F1** or F2) and log out/in |
| Uninstall | Remove the two lines from step 1, `sudo nixos-rebuild switch` |
| Start from a clean layout | Settings ▸ **Forget Saved Layouts**, or delete `~/.local/share/kwin-fractal/state.json` |

## 4. Worth knowing on this laptop

- **Panel:** your `panel-tablet-mode` service switches the panel between auto-hide (laptop) and
  always visible (tablet). Both work: with auto-hide the windows use the full height and the
  panel slides in over them; when it becomes always visible, the layout makes room (tested in the
  VM, also with the panel on another edge, removed and re-added).
- **KWin's own tiling** (drag to the left/right edge, Meta+arrows) is left on. For docked windows
  the layout wins: dropping at a screen edge docks along that edge, and Meta+arrows are undone.
  Dragging to the **top edge** maximizes in KWin, which here means "this window on its own".
  Floating windows can still use KWin's tiling. If the two tiling previews on screen-edge drags
  bother you, turn KWin's off in System Settings ▸ Window Management ▸ Window Behavior ▸ Screen
  Edges ("Maximize" / "Tile").
- **Touchscreen:** three-finger gestures move the camera. They take over KWin's own
  three-finger touchscreen gestures; set "Touchscreen camera gestures" to 4 fingers in the
  settings if you'd rather keep those.
- **Scaling:** tested at 100% and 150%.
- Apps with large minimum sizes (System Settings, some dialogs) can't shrink into small slots:
  they're drawn scaled down until you click them, which zooms in.

## 5. If something looks wrong

```sh
journalctl --user -f -t kwin_wayland                      # live log
busctl --user call org.kde.KWin /Fractal org.kde.fractal dumpState | head -c 2000
```

For a detailed log, put `QT_LOGGING_RULES=kwin_effect_fractal.debug=true` in
`~/.config/plasma-workspace/env/fractal.sh` (as `export …`) and log in again.

Not yet tried on real hardware: the touchscreen and touchpad gestures (tested with synthetic and
QEMU-injected input), a second physical monitor (tested with KWin's virtual outputs), and the
automatic switch to larger touch targets in tablet mode.
