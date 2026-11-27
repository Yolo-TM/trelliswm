#!/usr/bin/env bash
# Rust tests, compile the shim, rebuild the VM with the new plugin baked in, and reboot it.
# Waits until the plugin answers on D-Bus. The VM keeps its disk (vm/fractal-test.qcow2).
set -euo pipefail
cd "$(dirname "$0")/.."
(cd core && cargo test --release -q 2>&1 | grep -E "test result|FAILED|panicked" | grep -v "ok\. 0 passed" || true)
nix-shell --run 'cmake --build build >/tmp/fractal-build.log 2>&1' || { grep -E "error|FAILED" -A3 /tmp/fractal-build.log | head -40; exit 1; }
nix-build '<nixpkgs/nixos>' -A config.system.build.vm -I nixos-config=./vm/configuration.nix -o vm/result | tail -1
vm/ssh.sh 'sudo poweroff' 2>/dev/null || true
# Wait for qemu itself to exit (match its binary path, not shells that mention it).
while pgrep -f "^/nix/store/[^ ]*/bin/qemu-system" >/dev/null; do sleep 1; done
unset LD_LIBRARY_PATH
setsid ./vm/result/bin/run-fractal-vm-vm >/tmp/fractal-vm.log 2>&1 < /dev/null &
for _ in $(seq 1 90); do
  vm/ssh.sh 'busctl --user call org.kde.KWin /Fractal org.kde.fractal dumpState' >/dev/null 2>&1 && { echo "VM ready"; exit 0; }
  sleep 2
done
echo "VM did not come up; see /tmp/fractal-vm.log" >&2
exit 1
