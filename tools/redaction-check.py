"""The editor window clears the clipboard of the unredacted picture: run through tools/redaction-check.sh before a
release. Uses the window driver of tools/editor-shot.py, in a vdesk virtual desktop.

usage: redaction-check.py EDITOR_BINARY WORKDIR SHOTDIR
"""
import importlib.util
import os
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
spec = importlib.util.spec_from_file_location("shot", os.path.join(HERE, "editor-shot.py"))
shot = importlib.util.module_from_spec(spec)
spec.loader.exec_module(shot)
PIC = (1600, 900)
failures = []


def check(ok, what):
    print(("ok   " if ok else "FAIL ") + what, flush=True)
    if not ok:
        failures.append(what)


def clipboard(kind):
    r = subprocess.run(["vdesk", "sh", "timeout", "5", "wl-paste", "--no-newline", "--type", kind], capture_output=True)
    return r.stdout if r.returncode == 0 and r.stdout else None


def copy(kind, source):
    shot.sh("vdesk", "sh", "sh", "-c", f"{source} | wl-copy --type {kind} > /dev/null 2>&1")
    time.sleep(0.5)


path = os.path.join(shot.WORK, "a.png")
rig = shot.Rig((1200, 800))
try:
    for keys in ("chord ctrl+s", "chord ctrl+q"):
        # The clipboard holds the picture as it was opened, as after a capture. Ctrl+Q asks, and Enter saves.
        shot.sh("python3", "-I", os.path.join(HERE, "editor-fixture.py"), path, "1600", "900")
        copy("image/png", f"cat '{path}'")
        opened = open(path, "rb").read()
        check(clipboard("image/png") == opened, "the clipboard holds the opened picture")
        rig.launch(path)
        rig.send("key b")
        rig.drag((200, 300), (500, 400), PIC)
        rig.send(keys, settle=1.0)
        if keys == "chord ctrl+q":
            rig.send("key enter", settle=2.0)
        # A window that stays open offers the covered picture; a closing one empties the clipboard.
        held = clipboard("image/png")
        ok = held != opened if keys == "chord ctrl+s" else held is None
        check(ok, f"{keys}: the unredacted picture is gone from the clipboard")
        if rig.running():
            rig.close_editor()
    # Something else on the clipboard stays.
    shot.sh("python3", "-I", os.path.join(HERE, "editor-fixture.py"), path, "1600", "900")
    copy("text/plain", "printf other")
    rig.launch(path)
    rig.send("key b")
    rig.drag((200, 300), (500, 400), PIC)
    rig.send("chord ctrl+q", settle=1.0)
    rig.send("key enter", settle=2.0)
    check(clipboard("text/plain") == b"other", "a clipboard with other content is left alone")
finally:
    rig.stop()
if failures:
    sys.exit("redaction-check: FAILED: " + "; ".join(failures))
print("redaction-check: ok")
