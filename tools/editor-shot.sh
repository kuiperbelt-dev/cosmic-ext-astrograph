#!/bin/bash
# editor-shot.sh: draws the README picture of the editor (tools/editor-shot.py) in a vdesk virtual desktop. Never
# touches the live desktop; the editor runs with scratch config and state folders.
set -u
cd "$(dirname "$0")/.." || exit 1
ROOT=$PWD
export VDESK_NAME=${VDESK_NAME:-astroedit}
unset WAYLAND_DISPLAY DISPLAY DBUS_SESSION_BUS_ADDRESS
fail() { echo "${SCRIPT:-editor-shot}: FAIL: $*" >&2; exit 1; }
for tool in vdesk python3 $([ -n "${BINDIR:-}" ] || echo cargo) grim; do command -v $tool > /dev/null || fail "$tool is not installed"; done
python3 -I -c 'import ctypes; ctypes.CDLL("libxkbcommon.so.0")' 2> /dev/null || fail "libxkbcommon.so.0 is not installed"
if [ -z "${BINDIR:-}" ]; then
  cargo build --release -p cosmic-ext-astrograph-editor -p cosmic-ext-astrograph || fail "build"
  BINDIR=$ROOT/target/release
fi
BIN=$BINDIR/cosmic-ext-astrograph-editor
WORK=$ROOT/target/${SCRIPT:-editor-shot}
exec python3 -I "tools/${SCRIPT:-editor-shot}.py" "$BIN" "$WORK" "$ROOT/target/shots/editor"
