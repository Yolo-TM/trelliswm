#!/usr/bin/env bash
# The plugin's state from inside the VM, as JSON (optionally filtered by a jq program).
cd "$(dirname "$0")"
./ssh.sh 'busctl --user --json=short call org.kde.KWin /Fractal org.kde.fractal dumpState' | jq -r '.data[0]' | jq -c "${1:-.}"
