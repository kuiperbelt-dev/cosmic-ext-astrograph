#!/bin/bash
# speed.sh: measures, by hand, how long the selection takes from request to drawn (the service's own log line) and
# how long `screen` takes from client start to saved file, at 3440x1440 and 5120x2160 with an empty screen, in a
# nested cosmic-comp inside a private virtual desktop. docs/DESIGN.md has the budgets. Never touches the live desktop.
set -u
cd "$(dirname "$0")/.." || exit 1
ROOT=$PWD
unset WAYLAND_DISPLAY DISPLAY DBUS_SESSION_BUS_ADDRESS
export NEST=${NEST:-astrospeed}
V=${TMPDIR:-/tmp}/$NEST
export BINDIR=${BINDIR:-$ROOT/target/release}
fail() { echo "speed: FAIL: $*" >&2; exit 1; }
[ -x "$BINDIR/cosmic-ext-astrograph" ] || fail "no program in $BINDIR (cargo build --release)"
app() { "$ROOT/tools/nest.sh" in cosmic-ext-astrograph "$@" > /dev/null || fail "$1 failed"; }
stats() {   # reads one number per line
  sort -n | awk -v what="$1" '{ v[NR] = $1 } END { if (!NR) exit 1
    printf "%s: p50 %d ms, p95 %d ms, max %d ms (%d runs)\n", what, v[int(NR * 0.5 + 0.5)], v[int(NR * 0.95 + 0.5)], v[NR], NR }'
}
trap '"$ROOT/tools/nest.sh" stop > /dev/null 2>&1' EXIT

for size in 3440x1440 5120x2160; do
  "$ROOT/tools/nest.sh" stop > /dev/null 2>&1
  "$ROOT/tools/nest.sh" start "$size" > /dev/null || fail "could not start the nested compositor at $size"
  "$ROOT/tools/nest.sh" bg service cosmic-ext-astrograph serve
  sleep 1
  app screen   # the first capture connects to the compositor
  echo "$size, load $(cut -d' ' -f1-3 /proc/loadavg)"
  for _ in $(seq 30); do app region; sleep 0.4; app cancel; sleep 0.3; done
  sed -n 's/.*selection shown in \([0-9]*\) ms.*/\1/p' "$V/state/cosmic-ext-astrograph/log" |
    stats "  request to drawn" || fail "no selection was drawn"
  for _ in $(seq 20); do
    sleep 0.6
    start=$(date +%s%N)
    app screen
    echo $((($(date +%s%N) - start) / 1000000))
  done | stats "  screen to saved file" || fail "no capture was timed"
done
