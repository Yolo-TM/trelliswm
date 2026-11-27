#!/usr/bin/env bash
# An end-to-end scenario on a headless KWin with two virtual outputs, in its own D-Bus session and
# runtime dir (so it never touches a running Plasma session). Used by vm/test.nix, and runnable in
# the dev VM: vm/ssh.sh /mnt/src/vm/headless-scenario.sh
# Prints one line per step: "<step> <json>" with the plugin's arrangements and windows.
set -euo pipefail
runtime=$(mktemp -d)
chmod 700 "$runtime"
export XDG_RUNTIME_DIR=$runtime
# Its own config and saved state, separate from any real session of the same user.
export XDG_CONFIG_HOME=$runtime/config XDG_DATA_HOME=$runtime/data XDG_CACHE_HOME=$runtime/cache
mkdir -p "$XDG_CONFIG_HOME" "$XDG_DATA_HOME" "$XDG_CACHE_HOME"
# The plugin and Kirigami (for the overlays) come from the system profile.
export QT_PLUGIN_PATH=/run/current-system/sw/lib/qt-6/plugins${QT_PLUGIN_PATH:+:$QT_PLUGIN_PATH}
export QML_IMPORT_PATH=/run/current-system/sw/lib/qt-6/qml${QML_IMPORT_PATH:+:$QML_IMPORT_PATH}
# On failure, show what went wrong (stderr is noisy otherwise: portals, D-Bus activation).
trap 'status=$?; [ $status -ne 0 ] && { echo "--- scenario failed ($status)"; cat "$runtime/scenario.err" "$runtime/kwin.log" 2>/dev/null | tail -40; } >&2' EXIT
dbus-run-session -- bash -s 2>"$runtime/scenario.err" <<'INNER'
set -euo pipefail
kwin_wayland --virtual --output-count 2 --width 1280 --height 800 --socket wl-test --no-lockscreen >"$XDG_RUNTIME_DIR/kwin.log" 2>&1 &
B="busctl --user call org.kde.KWin /Fractal org.kde.fractal"
for _ in $(seq 1 100); do $B dumpState >/dev/null 2>&1 && break; sleep 0.2; done
count() { busctl --user --json=short call org.kde.KWin /Fractal org.kde.fractal dumpState | jq '.data[0] | fromjson | .kwin | length'; }
state() { echo "$1 $(busctl --user --json=short call org.kde.KWin /Fractal org.kde.fractal dumpState | jq -c '.data[0] | fromjson | {arrangements: (.arrangements | keys), windows: [.kwin[] | {class, frame, mode}] | sort_by(.class)}')"; }
run() {
  local before
  before=$(count)
  WAYLAND_DISPLAY=wl-test QT_QPA_PLATFORM=wayland setsid "$@" >/dev/null 2>&1 &
  for _ in $(seq 1 100); do [ "$(count)" -gt "$before" ] && break; sleep 0.2; done
  sleep 1
}
script() {
  printf '%s' "$1" > "$XDG_RUNTIME_DIR/s.js"
  id=$(busctl --user call org.kde.KWin /Scripting org.kde.kwin.Scripting loadScript ss "$XDG_RUNTIME_DIR/s.js" "s$RANDOM" | awk '{print $2}')
  busctl --user call org.kde.KWin "/Scripting/Script$id" org.kde.kwin.Script run
  sleep 1.5
}
effects() { busctl --user call org.kde.KWin /Effects org.kde.kwin.Effects "$1" s kwin_effect_fractal >/dev/null; }

run konsole
run kcalc
state two-windows
script 'workspace.sendClientToScreen(workspace.activeWindow, workspace.screens[1]);'
state sent-right
run konsole --separate
state third-window
$B command ss frame-window "" >/dev/null; sleep 1.5
state framed
sleep 1.5   # let it save
effects unloadEffect; sleep 1; effects loadEffect; sleep 2
state reloaded
$B command ss float-all "" >/dev/null; sleep 1.5
state floated
kill %1 2>/dev/null || true
INNER
