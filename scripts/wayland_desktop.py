"""Open the extracted package on a private Wayland compositor. Never request a lock."""

import argparse
from contextlib import contextmanager, nullcontext
import os
from pathlib import Path
import re
import subprocess
import tempfile

from gi.repository import GLib

from linux_desktop import private_desktop, wait_for

DISPLAY = "wayland-perto"


@contextmanager
def launch(command, env, log):
    with subprocess.Popen(command, cwd=env["HOME"], env=env, stdout=log, stderr=log) as process:
        try:
            yield process
        finally:
            if process.poll() is None:
                process.terminate()
                try:
                    process.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    process.kill()


def probe(desktop, gnome):
    if gnome:
        name, paths = "org.gnome.ScreenSaver", ["/org/gnome/ScreenSaver"]
    else:
        name = "org.freedesktop.ScreenSaver"
        paths = ["/org/freedesktop/ScreenSaver", "/ScreenSaver"]
    answered = False
    for path in paths:
        try:
            active, = desktop.rpc(name, path, name, "GetActive", "()", ())
            print(f"{name} {path} GetActive returned {active}")
            assert active is False
            answered = True
        except GLib.Error as error:
            print(f"{name} {path} unavailable ({error.message})")
    if not answered:
        print("No usable locker in this isolated session. This tests windowing only.")
    return answered


def run(home, gnome, proxy, require_locker):
    with private_desktop(home) as (desktop, env):
        # Allow packaged libraries and schemas in a separate prefix, never another display,
        # session ID, bus, home or shell user configuration.
        for key in ("XDG_DATA_DIRS", "GSETTINGS_SCHEMA_DIR", "LD_LIBRARY_PATH", "QT_PLUGIN_PATH",
                    "QML2_IMPORT_PATH", "GI_TYPELIB_PATH", "GNOME_SHELL_DATADIR",
                    "LIBGWEATHER_LOCATIONS_PATH"):
            if key in os.environ:
                env[key] = os.environ[key]
        env.update(XDG_SESSION_TYPE="wayland", XDG_CURRENT_DESKTOP="GNOME" if gnome else "KDE",
                   GSETTINGS_BACKEND="memory", LIBGL_ALWAYS_SOFTWARE="1", KWIN_COMPOSE="Q")
        if gnome:
            command = ["gnome-shell", "--wayland", "--no-x11", "--headless",
                       "--virtual-monitor", "1280x900", "--wayland-display", DISPLAY]
        else:
            command = ["kwin_wayland", "--virtual", "--width", "1280", "--height", "900",
                       "--socket", DISPLAY]

        with launch(command, env, None) as compositor:
            def ready():
                assert compositor.poll() is None, "Compositor closed before opening its socket"
                return (home / DISPLAY).is_socket()

            wait_for(ready, "private Wayland socket", 30)
            service = launch(["gjs", "-m", str(proxy)], env, None) if gnome and proxy else nullcontext()
            client = dict(env, WAYLAND_DISPLAY=DISPLAY, WAYLAND_DEBUG="client")
            trace = home / "client.log"
            with service, trace.open("w") as log, launch([home / "perto"], client, log) as process:
                wait_for(lambda: desktop.item, "tray registration", 30)

                def mapped():
                    assert process.poll() is None, "Perto exited too early"
                    data = trace.read_text(errors="replace")
                    return ('set_title("Perto")' in data
                            and re.search(r"wl_surface[#@]\d+\.attach\(wl_buffer", data)
                            and re.search(r"wl_surface[#@]\d+\.commit\(\)", data))

                wait_for(mapped, "native Wayland frame", 30)
                if gnome:
                    wait_for(lambda: "org.gnome.Shell" in desktop.rpc(
                        "org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus",
                        "ListNames", "()", ())[0], "GNOME Shell", 30)
                available = probe(desktop, gnome)
                desktop.choose("Sair do Perto")
                assert process.wait(timeout=12) == 0
                print("Wayland frame and tray quit verified")
                if require_locker and not available:
                    raise RuntimeError("Expected a working GetActive endpoint")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("desktop", choices=["gnome", "kde"])
    parser.add_argument("--require-locker", action="store_true", help="Fail if GetActive is unavailable")
    parser.add_argument("--gnome-proxy", type=Path, help="Path to the GNOME ScreenSaver proxy script")
    args = parser.parse_args()
    path = args.gnome_proxy or Path("/usr/share/gnome-shell/org.gnome.ScreenSaver")
    if args.gnome_proxy and not path.is_file():
        parser.error("Missing GNOME proxy")
    with tempfile.TemporaryDirectory() as tmp:
        run(Path(tmp), args.desktop == "gnome", path.resolve() if path.is_file() else None,
            args.require_locker)
