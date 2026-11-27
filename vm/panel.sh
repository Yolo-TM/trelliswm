#!/usr/bin/env bash
# Change the VM's Plasma panel through plasmashell scripting, then print the windows' frames.
#   vm/panel.sh 'panels()[0].hiding = "autohide"'
cd "$(dirname "$0")"
./ssh.sh "busctl --user call org.kde.plasmashell /PlasmaShell org.kde.PlasmaShell evaluateScript s '$1' >/dev/null"
sleep "${2:-2.5}"
./state.sh '[.kwin[] | "\(.class | split(" ")[1]) \(.frame | map(floor) | tostring) mode \(.mode)"]'
