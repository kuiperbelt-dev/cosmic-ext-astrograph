#!/bin/bash
# redaction-check.sh: the editor window clears the clipboard after a redaction (tools/redaction-check.py). Run before
# a release; never touches the live desktop.
command -v wl-paste > /dev/null || { echo "redaction-check: FAIL: wl-paste is not installed" >&2; exit 1; }
SCRIPT=redaction-check exec "$(dirname "$0")/editor-shot.sh"
