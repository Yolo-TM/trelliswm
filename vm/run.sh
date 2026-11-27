#!/usr/bin/env bash
# Build the test VM (only the plugin rebuilds after code changes) and start it.
# SSH in with: ssh -p 2222 -i vm/id_ed25519 test@localhost
set -euo pipefail
cd "$(dirname "$0")/.."

[ -f vm/id_ed25519 ] || ssh-keygen -q -t ed25519 -N '' -C fractal-vm -f vm/id_ed25519

nix-build '<nixpkgs/nixos>' -A config.system.build.vm \
  -I nixos-config=./vm/configuration.nix -o vm/result

# The host session may export LD_LIBRARY_PATH from a newer glibc; qemu must not see it.
unset LD_LIBRARY_PATH
exec ./vm/result/bin/run-fractal-vm-vm "$@"
