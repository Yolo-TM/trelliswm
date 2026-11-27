#!/usr/bin/env bash
# Exact pointer input for the VM through QEMU's QMP socket (the usb-tablet is absolute, so no
# pointer acceleration gets in the way). Coordinates are screen px of a W×H display.
#   vm/pointer.sh move X Y | down | up | rightclick X Y | drag X1 Y1 X2 Y2 [steps] [hold_ms_at_end]
set -euo pipefail
cd "$(dirname "$0")"
W=${FRACTAL_W:-1440}
H=${FRACTAL_H:-900}

qmp() {
  { echo '{"execute":"qmp_capabilities"}'; echo "$1"; sleep 0.05; } | socat - UNIX-CONNECT:qmp.sock >/dev/null
}
abs() {
  local x=$(( $1 * 32767 / W )) y=$(( $2 * 32767 / H ))
  qmp "{\"execute\":\"input-send-event\",\"arguments\":{\"events\":[{\"type\":\"abs\",\"data\":{\"axis\":\"x\",\"value\":$x}},{\"type\":\"abs\",\"data\":{\"axis\":\"y\",\"value\":$y}}]}}"
}
btn() {
  qmp "{\"execute\":\"input-send-event\",\"arguments\":{\"events\":[{\"type\":\"btn\",\"data\":{\"down\":$1,\"button\":\"${2:-left}\"}}]}}"
}

case "$1" in
  move) abs "$2" "$3" ;;
  down) btn true ;;
  up) btn false ;;
  rightclick) abs "$2" "$3"; sleep 0.1; btn true right; sleep 0.1; btn false right ;;
  drag)
    steps=${6:-20}
    abs "$2" "$3"; sleep 0.2; btn true; sleep 0.2
    for i in $(seq 1 "$steps"); do
      abs $(( $2 + ($4 - $2) * i / steps )) $(( $3 + ($5 - $3) * i / steps )); sleep 0.03
    done
    sleep "$(echo "${7:-200}" | awk '{print $1/1000}')"
    btn false ;;
  *) echo "usage: $0 move X Y | down | up | drag X1 Y1 X2 Y2 [steps] [hold_ms]" >&2; exit 1 ;;
esac
