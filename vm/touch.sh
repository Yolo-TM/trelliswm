#!/usr/bin/env bash
# Real touchscreen input for the VM through QEMU's QMP socket and the virtio-multitouch device,
# so events go through KWin's whole input chain (unlike the D-Bus test hooks).
#   vm/touch.sh down SLOT X Y | move SLOT X Y | up SLOT
#   vm/touch.sh pinch CX CY R0 R1 [fingers] [steps]   (spread fingers from radius R0 to R1)
#   vm/touch.sh drag X1 Y1 X2 Y2 [steps]               (one finger)
set -euo pipefail
cd "$(dirname "$0")"
W=${FRACTAL_W:-1440}
H=${FRACTAL_H:-900}

qmp() {
  { echo '{"execute":"qmp_capabilities"}'; echo "{\"execute\":\"input-send-event\",\"arguments\":{\"events\":[$1]}}"; sleep 0.02; } \
    | socat - UNIX-CONNECT:qmp.sock >/dev/null
}
ev() { echo "{\"type\":\"mtt\",\"data\":{\"type\":\"$1\",\"slot\":$2,\"tracking-id\":$3,\"axis\":\"${4:-x}\",\"value\":${5:-0}}}"; }
pos() { # slot x y -> two data events
  echo "$(ev data "$1" "$1" x $(( $2 * 32767 / W ))),$(ev data "$1" "$1" y $(( $3 * 32767 / H )))"
}
# Each touch needs a fresh tracking id, and lifting sends -1 (the kernel drops unchanged values).
down() {
  local tid=$(( RANDOM % 30000 + 1 ))
  echo "$tid" > "/tmp/fractal-touch-$1"
  qmp "$(ev begin "$1" "$tid"),$(pos "$1" "$2" "$3")"
}
# Select the finger's slot (an update with its tracking id), then its position.
move() { qmp "$(ev update "$1" "$(cat "/tmp/fractal-touch-$1")"),$(pos "$1" "$2" "$3")"; }
up() { qmp "$(ev end "$1" -1)"; }

case "$1" in
  down) down "$2" "$3" "$4" ;;
  move) move "$2" "$3" "$4" ;;
  up) up "$2" ;;
  drag)
    steps=${6:-15}
    down 0 "$2" "$3"; sleep 0.1
    for i in $(seq 1 "$steps"); do move 0 $(( $2 + ($4 - $2) * i / steps )) $(( $3 + ($5 - $3) * i / steps )); sleep 0.03; done
    sleep 0.2; up 0 ;;
  pinch)
    cx=$2 cy=$3 r0=$4 r1=$5 n=${6:-3} steps=${7:-12}
    # Fingers around the centre at 0°, 120°, 240° (for 3), as integer offsets.
    dx=(1000 -500 -500 0) dy=(0 866 -866 1000)
    for f in $(seq 0 $((n - 1))); do down "$f" $(( cx + dx[f] * r0 / 1000 )) $(( cy + dy[f] * r0 / 1000 )); done
    sleep 0.1
    for i in $(seq 1 "$steps"); do
      r=$(( r0 + (r1 - r0) * i / steps ))
      for f in $(seq 0 $((n - 1))); do move "$f" $(( cx + dx[f] * r / 1000 )) $(( cy + dy[f] * r / 1000 )); done
      sleep 0.04
    done
    sleep 0.2
    for f in $(seq 0 $((n - 1))); do up "$f"; done ;;
  *) echo "usage: see header" >&2; exit 1 ;;
esac
