"""Draws the README's picture of the editor: marks made in the real window, in a vdesk virtual desktop, with pointer
and key events. tools/readme-shots.sh runs it through tools/editor-shot.sh.

usage: editor-shot.py EDITOR_BINARY WORKDIR SHOTDIR
"""
import os
import re
import shutil
import socket
import struct
import subprocess
import sys
import tempfile
import time

BIN, WORK, SHOTS = sys.argv[1], sys.argv[2], sys.argv[3]
HERE = os.path.dirname(os.path.abspath(__file__))
NAME = os.environ.get("VDESK_NAME", "astroedit")
RUN = f"/run/user/{os.getuid()}/vdesk-{NAME}"
NO_SERVICE = os.path.join(WORK, "no-service.sock")
for var in ("WAYLAND_DISPLAY", "DISPLAY", "DBUS_SESSION_BUS_ADDRESS"):
    os.environ.pop(var, None)
os.environ["VDESK_NAME"] = NAME
os.makedirs(WORK, exist_ok=True)
os.makedirs(SHOTS, exist_ok=True)

def sh(*cmd, **kw):
    return subprocess.run(cmd, check=kw.pop("check", True), capture_output=True, text=True, **kw)


class Rig:
    def __init__(self, size, config=None, scale=1.0):
        # `w` and `h` are logical, as pointer positions are; the output has `scale` times as many pixels.
        self.w, self.h = size
        self.scale = scale
        sh("vdesk", "stop", check=False)
        sh("vdesk", "start", f"{round(self.w * scale)}x{round(self.h * scale)}")
        if scale != 1.0:
            sh("vdesk", "sh", "swaymsg", "output", "HEADLESS-1", "scale", str(scale))
        wl = sh("vdesk", "sh", "sh", "-c", "echo $XDG_RUNTIME_DIR/$WAYLAND_DISPLAY").stdout.strip()
        assert wl != f"/run/user/{os.getuid()}/wayland-1", "refusing the live session"
        self.sock = os.path.join(WORK, "vinput.sock")
        if os.path.exists(self.sock):
            os.unlink(self.sock)
        self.vinput = subprocess.Popen(
            ["python3", "-I", os.path.join(HERE, "vinput.py"), wl, str(self.w), str(self.h), "--listen", self.sock],
            stdout=open(os.path.join(WORK, "vinput.log"), "w"), stderr=subprocess.STDOUT, start_new_session=True)
        for _ in range(50):
            if os.path.exists(self.sock):
                break
            time.sleep(0.1)
        self.config = config
        self.cursor = None
        # A runtime folder of the editor's own, holding only the virtual desktop's Wayland socket: vdesk's own
        # runtime folder is the live session's, with the sockets of the user's running programs.
        self.runtime = tempfile.mkdtemp(prefix="astro-run-")
        os.symlink(wl, os.path.join(self.runtime, os.path.basename(wl)))
        self.home = os.path.join(WORK, "home")
        for sub_ in ("Pictures", "data", "cache"):
            os.makedirs(os.path.join(self.home, sub_), exist_ok=True)

    def stop(self):
        self.vinput.terminate()
        shutil.rmtree(self.runtime, ignore_errors=True)
        # vdesk stop deletes its folder; the editor's log stays in the work folder for a failure to be read.
        if os.path.exists(f"{RUN}/run.log"):
            shutil.copy(f"{RUN}/run.log", os.path.join(WORK, "run.log"))
        sh("vdesk", "stop", check=False)

    def launch(self, path, dark=True, perf=False, binary=None, opens=True, env_extra=(), profile=None):
        cfg = os.path.join(WORK, f"config-{profile}" if profile else "config-dark" if dark else "config-light")
        if profile:
            # A made-up theme in the v2 format, never the user's own.
            sh(os.path.join(HERE, "theme-profile.sh"), cfg, profile)
        else:
            mode = os.path.join(cfg, "cosmic", "com.system76.CosmicTheme.Mode", "v1")
            os.makedirs(mode, exist_ok=True)
            open(os.path.join(mode, "is_dark"), "w").write("true" if dark else "false")
        state = os.path.join(WORK, "state")
        os.makedirs(state, exist_ok=True)
        # About shows the installed icon: a data folder that holds it, before the system's.
        data = os.path.join(WORK, "share")
        icons = os.path.join(data, "icons", "hicolor", "scalable", "apps")
        os.makedirs(icons, exist_ok=True)
        shutil.copy(os.path.join(HERE, "..", "res", "dev.kuiperbelt.Astrograph.svg"), icons)
        dirs = f"{data}:{os.environ.get('XDG_DATA_DIRS') or '/usr/local/share:/usr/share'}"
        # vdesk shares the live XDG_RUNTIME_DIR: without its own socket path the editor would hand pictures to a
        # service running on the user's desktop. No service listens here, so copies stay in the virtual desktop.
        env = ["env", f"XDG_RUNTIME_DIR={self.runtime}", f"HOME={self.home}", f"XDG_DATA_HOME={self.home}/data",
               f"XDG_CACHE_HOME={self.home}/cache", f"XDG_CONFIG_HOME={cfg}", f"XDG_STATE_HOME={state}", f"XDG_DATA_DIRS={dirs}", f"ASTROGRAPH_SOCKET={NO_SERVICE}",
               "ASTROGRAPH_EDITOR_TRACE=1", "KUIPERBELT_LOG=stderr"]
        if perf:
            env.append("ASTROGRAPH_EDITOR_PERF=1")
        env += list(env_extra)
        self.mark = os.path.getsize(f"{RUN}/run.log") if os.path.exists(f"{RUN}/run.log") else 0
        out = sh("vdesk", "run", *env, binary or BIN, path).stdout
        self.pid = int(re.search(r"started pid (\d+)", out)[1])
        self.wait_log("opened|open failed")
        with open(f"/proc/{self.pid}/environ", "rb") as f:
            seen = dict(v.split("=", 1) for v in f.read().decode(errors="replace").split("\0") if "=" in v)
        assert seen["XDG_RUNTIME_DIR"] == self.runtime and seen["HOME"] == self.home, "the editor's folders"
        assert seen["DBUS_SESSION_BUS_ADDRESS"] != f"unix:path=/run/user/{os.getuid()}/bus", "the live bus"
        if not opens:
            time.sleep(0.5)
            return
        self.wait_log("Resized")
        time.sleep(0.8)
        m = re.findall(r"Resized\(Size \{ width: ([\d.]+), height: ([\d.]+) \}\)", self.log())
        self.surface = (float(m[-1][0]), float(m[-1][1]))
        self.calibrate()

    def log(self):
        with open(f"{RUN}/run.log", errors="replace") as f:
            if os.path.getsize(f"{RUN}/run.log") < self.mark:
                self.mark = 0
            f.seek(self.mark)
            return f.read()

    def wait_log(self, pattern, timeout=20):
        end = time.time() + timeout
        while time.time() < end:
            if re.search(pattern, self.log()):
                return True
            time.sleep(0.1)
        return False

    def send(self, *lines, settle=0.0):
        s = socket.socket(socket.AF_UNIX)
        s.settimeout(10)
        s.connect(self.sock)
        f = s.makefile("rw")
        for line in lines:
            f.write(line + "\n")
            f.flush()
            ans = f.readline().strip()
            assert ans == "done", (line, ans)
        s.close()
        time.sleep(settle)

    def calibrate(self):
        """Finds where the picture area's top left is on screen from the editor's own pointer trace."""
        # A move made before the window has the pointer is lost, so it is made until the editor reports one.
        for _ in range(30):
            self.send("move 300 300", "move 310 320")
            if self.wait_log(r"Move\(", timeout=1):
                break
        time.sleep(0.3)
        m = re.findall(r"Move\(Point \{ x: ([\d.]+), y: ([\d.]+) \}\)", self.log())
        x, y = float(m[-1][0]), float(m[-1][1])
        self.origin = (310 - x, 320 - y)


    def to_screen(self, p, pic):
        sw, sh_ = self.surface
        s = min((sw - 48) / pic[0], (sh_ - 48) / pic[1], 1.0 / self.scale)  # a 24 px margin around a fitted picture
        return (self.origin[0] + sw / 2 + (p[0] - pic[0] / 2) * s, self.origin[1] + sh_ / 2 + (p[1] - pic[1] / 2) * s)

    def drag(self, a, b, pic, steps=4, mods=()):
        (ax, ay), (bx, by) = self.to_screen(a, pic), self.to_screen(b, pic)
        cmds = [f"press {m}" for m in mods]
        cmds += [f"move {ax:.0f} {ay:.0f}", "down"]
        for i in range(1, steps + 1):
            cmds.append(f"move {ax + (bx - ax) * i / steps:.0f} {ay + (by - ay) * i / steps:.0f}")
        cmds += ["up"] + [f"release {m}" for m in reversed(mods)]
        self.send(*cmds, settle=0.25)

    def click(self, p, pic):
        x, y = self.to_screen(p, pic)
        self.send(f"move {x:.0f} {y:.0f}", "down", "up", settle=0.25)

    def shot(self, name):
        path = os.path.join(SHOTS, name)
        sh("vdesk", "shot", path)
        return path

    def running(self):
        """True while the editor this rig started is alive (a zombie is not)."""
        try:
            with open(f"/proc/{self.pid}/stat") as f:
                return f.read().rsplit(")", 1)[1].split()[0] != "Z"
        except OSError:
            return False

    def close_editor(self):
        """Stops the editor this rig started, by its process id."""
        if self.running():
            os.kill(self.pid, 15)
        time.sleep(0.5)


def picture():
    """docs/images/editor.png: marks on the picture in README_SOURCE, the map window of tools/scene.py at 200 %, with
    20 logical pixels around it. With README_NARROW set, the picture is the map alone (README_SOURCE cut to it),
    marked with the stops and the note, and the window is narrowed to 545 x 640 before the shot."""
    narrow = "README_NARROW" in os.environ
    d = os.path.join(WORK, "readme")
    shutil.rmtree(d, ignore_errors=True)
    os.makedirs(d)
    path = os.path.join(d, "Fern Lake.png")
    shutil.copy(os.environ["README_SOURCE"], path)
    with open(path, "rb") as f:
        pic = struct.unpack(">II", f.read(24)[16:])
    rig = Rig((1200, 760), scale=2)
    try:
        r = rig
        r.launch(path, profile=os.environ.get("README_PROFILE", "dark"))

        def slide(share):
            """Sets the side panel's only slider."""
            r.send(f"move {round(r.w - 200 + share * 164)} 237", "down", "up", settle=0.3)

        # Points are given in the window's logical pixels; the picture is at 200 % and starts 20 pixels outside it.
        def at(x, y):
            # The map alone starts at (716, 144) of the whole picture.
            left, top = (716, 144) if narrow else (0, 0)
            return ((x + 20) * 2 - left, (y + 20) * 2 - top)

        # The four stops of the hike, in order.
        r.send("key n", settle=0.3)
        slide(0.30 if narrow else 0.16)
        for stop in ((516, 433), (433, 262), (610, 140), (742, 287)):
            r.click(at(*stop), pic)
        if not narrow:
            # The last ferry, highlighted; the phone number and the door code, hidden.
            r.send("key h", settle=0.3)
            slide(0.26)
            r.drag(at(14, 388), at(206, 388), pic)
            r.send("key b")
            r.drag(at(102, 464), at(178, 480), pic)
            r.drag(at(102, 486), at(178, 502), pic)
        r.send("key t", settle=0.3)
        slide(0.38 if narrow else 0.18)
        # White, the seventh color.
        r.send(f"move {r.w - 147} 170", "down", "up", settle=0.3)
        r.click(at(500, 345), pic)
        r.send("chord shift+s", "text wim", "key space", "text here", "key esc", settle=0.3)
        r.send("key a", settle=0.3)
        slide(0.28 if narrow else 0.17)
        r.drag(at(609, 366), at(646, 400), pic)
        # The new arrow is still selected.
        r.send("key esc", settle=0.3)
        r.send("move 20 740", settle=0.3)
        if narrow:
            r.w, r.h = 545, 640
            sh("vdesk", "sh", "swaymsg", "output", "HEADLESS-1", "resolution", f"{r.w * 2}x{r.h * 2}")
            r.send("move 4 630", settle=1.5)
        r.shot(os.environ["README_OUT"])
        r.close_editor()
    finally:
        rig.stop()


if __name__ == "__main__":
    picture()
