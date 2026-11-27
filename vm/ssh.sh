#!/usr/bin/env bash
# Run a command inside the VM as `test`, inside the Plasma session's environment.
cd "$(dirname "$0")"
exec ssh -p 2222 -i id_ed25519 -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o LogLevel=ERROR test@localhost \
  "export XDG_RUNTIME_DIR=/run/user/\$(id -u) DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/\$(id -u)/bus WAYLAND_DISPLAY=wayland-0; $*"
