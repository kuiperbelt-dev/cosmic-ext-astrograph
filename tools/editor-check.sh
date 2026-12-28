#!/bin/bash
# editor-check.sh [scenario ...]: drives the real editor window in a vdesk virtual desktop with pointer and key events
# (tools/vinput.py) and checks the saved pixels against hand-written expectations. Scenarios: marks, close, narrow,
# perf, scale, text, safety, ocr, help, menus, dialogs. Screenshots go to target/shots/editor/. Never touches the live desktop; the editor runs with scratch config
# and state folders.
set -u
cd "$(dirname "$0")/.." || exit 1
ROOT=$PWD
export VDESK_NAME=${VDESK_NAME:-astroedit}
unset WAYLAND_DISPLAY DISPLAY DBUS_SESSION_BUS_ADDRESS
fail() { echo "editor-check: FAIL: $*" >&2; exit 1; }
for tool in vdesk python3 $([ -n "${BINDIR:-}" ] || echo cargo) grim; do command -v $tool > /dev/null || fail "$tool is not installed"; done
python3 -I -c 'import ctypes; ctypes.CDLL("libxkbcommon.so.0")' 2> /dev/null || fail "libxkbcommon.so.0 is not installed"
if [ -z "${BINDIR:-}" ]; then
  cargo build --release -p cosmic-ext-astrograph-editor -p cosmic-ext-astrograph || fail "build"
  BINDIR=$ROOT/target/release
fi
BIN=$BINDIR/cosmic-ext-astrograph-editor
WORK=$ROOT/target/editor-check
exec python3 -I tools/editor-check.py "$BIN" "$WORK" "$ROOT/target/shots/editor" "$@"
