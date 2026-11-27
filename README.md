# kwin-fractal

Nested docking with a zoomable camera for KDE Plasma 6 (KWin), modelled on
[TrellisWM](https://trelliswm.app). A KWin effect plugin: a thin C++ shim (`src/`) over a
Rust core (`core/`) whose layout model is ported from [Trellis](https://github.com/DanFessler/trellis).

**Private, non-commercial use only.** The ported core is a derivative of Trellis, licensed under
`LICENSES/LicenseRef-Danfessler-NonCommercial-1.0.md`. Do not publish or relicense this repository.

## What it does

- **Dock by dragging** a window by its title bar (mouse or touch) onto another window's edge, the
  gap between two windows, or the screen edge. Picking a window up closes its gap; the others
  make room for a slot where it would land. Drop on the Desktop to float it.
- **Nest without limit.** Drag the gap between docked windows (mouse or touch) or a window's
  border to resize; dividers push their neighbours as far as needed.
- **Tab groups:** drop a window on the middle of another and pause, across apps. Click (or tap)
  a tab to switch; drag a tab out of the strip to tear it off (it then moves like any window).
- **Camera:** show everything, step in/out a level (in = toward the pointer), move to the
  neighbouring space, back/forward history, the focused window on its own, saved views 1–9.
  Animated with Trellis's spring (camera) and 460 ms ease-out (layout).
- **Too small to use:** windows smaller than the app accepts draw scaled down (click to zoom in);
  below 160×64 they show their app icon and colour.
- **The Desktop** is part of the arrangement; hide it to give its space to the windows.
- One arrangement and camera per output and virtual desktop. Sending a window to another screen
  (shortcut, window menu, or dragging it across) docks it into that screen's arrangement.
- Maximizing a docked window frames it on its own instead; fullscreen windows are left alone and
  return to their slot.
- **Persistence:** arrangements and cameras are saved to `~/.local/share/kwin-fractal/state.json`
  and restored after a KWin restart or re-login. Returning windows reclaim their place by app
  (and title); places of windows that don't come back within 30 s are given to their neighbours.
- **Group tiles:** a group too small to see becomes one tile lined with its parts; click or tap
  to zoom in.
- **Tray icon** with TrellisWM's menu (left-click: show everything), and a **settings page**.
- Unloading the effect floats every window back on screen (after saving).

**How to use it — every shortcut, mouse move, gesture and menu: [USAGE.md](USAGE.md).**
**Trying it on the real system (install, turn on, ways out): [TRY-LIVE.md](TRY-LIVE.md).**

## Settings

System Settings ▸ Window Management ▸ Desktop Effects ▸ Fractal ▸ Configure, or **Settings…** in
the tray menu.
Stored in `kwinrc`, group `[Effect-kwin_effect_fractal]`: `Gap=8`,
`DockNewWindows=true`, `TouchFingers=3`, `TabHoldMs=450`, `LayoutMs=460`, `GestureModifier=Meta`
(or `Alt`, `Ctrl`), `GesturesWithoutModifier=false`, `ShowTrayIcon=true`,
`ExcludedApps=kwin_fractal_config` (app ids; "Don't Arrange" adds to it). Tablet mode enlarges
touch targets automatically. D-Bus commands are listed in USAGE.md.

## Layout

- `core/`: Rust crate `fractal-core`. `tree`, `spatial`, `resize`, `document`, `motion`,
  `navigation` are ported from Trellis (with its tests in `core/tests/`); `gestures` and
  `engine` (the window manager) are new. `ffi.rs` is the `cxx` bridge.
- `src/kwin/`: `FractalEffect` (an `OffscreenEffect`: transformed windows render through a
  texture, 1:1 windows paint directly) and `FractalInputFilter`.
- `src/ui/Overlays.qml`: drop slots, snap targets, the zoom rectangle, icon cards, tab strips,
  group tiles.
- `src/config/`: the settings page (a KCM in `kwin/effects/configs`).
- `nix/package.nix`: builds against the KWin of the current `<nixpkgs>` channel (the ABI must
  match exactly, so rebuild after channel updates).
- `vm/`: the throwaway test VM. `third_party/trellis`: upstream reference, pinned submodule.

## Develop

```sh
cd core && cargo test && cargo clippy                             # core logic, no KWin needed
nix-shell --run 'cmake -B build -G Ninja && cmake --build build'  # compile the plugin only
```

Never load the plugin on the host; test in the VM.

## Test VM

```sh
vm/run.sh                    # build the VM (plugin baked in) and start it; QEMU window opens
vm/rebuild.sh                # tests + compile + rebuild VM + reboot it, waits until ready
vm/ssh.sh 'konsole &'        # run things inside the Plasma session
vm/state.sh '.kwin'          # the plugin's state as JSON (jq filter optional)
vm/pointer.sh drag 360 15 700 600 15 300   # exact mouse input through QEMU's QMP socket
vm/touch.sh pinch 180 640 40 160 3         # real touchscreen input (virtio-multitouch via QMP)
vm/panel.sh 'panels()[0].hiding = "autohide"'   # change the panel, print where windows end up
vm/ssh.sh 'spectacle -b -n -f -o /mnt/src/build/shots/x.png'   # screenshot into ./build/shots
vm/ssh.sh 'sudo poweroff'
rm vm/fractal-test.qcow2     # reset the VM's disk
```

The VM is 1440×900 with a virtual touchscreen (`vm/touch.sh` drives it through QEMU, so events
go through KWin's whole input chain); D-Bus `testPinch`/`testTouch`/`testScroll`
drive gestures through the same code paths as real input. The repo is shared at `/mnt/src` and
the VM uses the host's `/nix/store`. Plasma's panel only reserves its space ~10 s after login,
so open test windows after that.

## Automated test

```sh
nix-build vm/test.nix                         # ~1 min once built
vm/ssh.sh /mnt/src/vm/headless-scenario.sh    # the same scenario in the dev VM (OpenGL)
```

A minimal NixOS VM (no Plasma) runs `vm/headless-scenario.sh`: a headless KWin with two virtual
outputs in its own D-Bus session and data dirs. It docks windows, sends one to the second
output, frames a window, reloads the plugin (persistence) and floats everything, checking each
step. The test VM composites in software, so it also covers the no-OpenGL path.

## Not done yet

- Real touch hardware, touchpads and a second physical monitor are untested. The touchscreen path
  is tested with real kernel events (QEMU's virtio-multitouch), touchpad pinch only with
  synthetic events, multi-monitor with KWin's virtual outputs.
- The automatic switch to larger touch targets in tablet mode is untested (the VM can't enter
  tablet mode).
- UI strings aren't translatable (no i18n).

## CI (GitHub Actions)

`.github/workflows/ci.yml` runs on every push, daily, and on demand, without flakes: Nix with
`NIX_PATH=nixpkgs=channel:nixos-26.05` (the same channel as the laptop), then the Rust tests and
clippy, the plugin build, an evaluation of the NixOS module, and the end-to-end VM test
(`vm/test.nix`, with KVM). The `third_party/trellis` submodule isn't needed for any of it.

### Binary cache (optional: build in CI instead of on the laptop)

Nix only downloads a build instead of building it when the result would be identical, which here
means the same source and the **same nixpkgs revision** as the laptop's channel. CI rebuilds
against the newest `nixos-26.05` daily, so after `sudo nix-channel --update` the laptop's revision
normally matches CI's latest build. To use those builds:

1. Create a cache on [cachix.org](https://cachix.org), add its name as the repository variable
   `CACHIX_CACHE` and a write token as the secret `CACHIX_AUTH_TOKEN`. CI then pushes every build.
2. On the laptop, add the cache to the NixOS config:
   ```nix
   nix.settings.substituters = [ "https://<name>.cachix.org" ];
   nix.settings.trusted-public-keys = [ "<name>.cachix.org-1:<key from the cache's page>" ];
   ```

Cachix's free caches are **public**, which would publish the built plugin; a private cache is a
paid plan (it then also needs a read token on the laptop). Without a cache, the laptop builds the
plugin itself, which takes a few minutes.
