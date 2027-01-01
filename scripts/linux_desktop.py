"""Exercise the extracted Linux app with a private display, bus and home directory."""

import argparse
from contextlib import contextmanager
import json
import os
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile
import threading
import time

from gi.repository import Gio, GLib
from Xlib import X, display
from Xlib.ext import xtest

import dist
import private_bluez

if not __debug__:
    raise RuntimeError("Desktop checks require Python assertions")

WATCHER = "org.kde.StatusNotifierWatcher"
NOTIFICATIONS = "org.freedesktop.Notifications"
MENU = "com.canonical.dbusmenu"
HOST = """<node>
<interface name="org.kde.StatusNotifierWatcher">
  <method name="RegisterStatusNotifierItem"><arg type="s" direction="in"/></method>
  <property name="IsStatusNotifierHostRegistered" type="b" access="read"/>
</interface>
<interface name="org.freedesktop.Notifications">
  <method name="GetCapabilities"><arg type="as" direction="out"/></method>
  <method name="GetServerInformation">
    <arg type="s" direction="out"/><arg type="s" direction="out"/>
    <arg type="s" direction="out"/><arg type="s" direction="out"/>
  </method>
  <method name="Notify">
    <arg type="s"/><arg type="u"/><arg type="s"/><arg type="s"/><arg type="s"/>
    <arg type="as"/><arg type="a{sv}"/><arg type="i"/><arg type="u" direction="out"/>
  </method>
  <method name="CloseNotification"><arg type="u"/></method>
</interface>
</node>"""


def wait_for(check, label, timeout=10):
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        if result := check():
            return result
        time.sleep(0.05)
    raise RuntimeError(f"Timed out waiting for {label}")


class Desktop:
    def __init__(self, address):
        self.item = None
        self.alerts = []
        flags = Gio.DBusConnectionFlags
        self.bus = Gio.DBusConnection.new_for_address_sync(
            address, flags.AUTHENTICATION_CLIENT | flags.MESSAGE_BUS_CONNECTION, None, None)
        self.node = Gio.DBusNodeInfo.new_for_xml(HOST)
        for iface, path in [(WATCHER, "/StatusNotifierWatcher"),
                            (NOTIFICATIONS, "/org/freedesktop/Notifications")]:
            self.bus.register_object(path, self.node.lookup_interface(iface), self.call,
                                     lambda *_: GLib.Variant("b", True), None)
            result = self.rpc("org.freedesktop.DBus", "/org/freedesktop/DBus",
                              "org.freedesktop.DBus", "RequestName", "(su)", (iface, 4))
            assert result == (1,), result
        self.loop = GLib.MainLoop()
        self.thread = threading.Thread(target=self.loop.run, daemon=True)
        self.thread.start()

    def rpc(self, dest, path, iface, method, signature, args):
        return self.bus.call_sync(dest, path, iface, method, GLib.Variant(signature, args),
                                  None, Gio.DBusCallFlags.NONE, 3000, None).unpack()

    def call(self, _bus, _sender, _path, _iface, method, args, invocation):
        result = None
        if method == "RegisterStatusNotifierItem":
            self.item, = args.unpack()
        elif method == "GetCapabilities":
            result = GLib.Variant("(as)", (["body"],))
        elif method == "GetServerInformation":
            result = GLib.Variant("(ssss)", ("Private desktop", "Perto", "1", "1.2"))
        elif method == "Notify":
            self.alerts.append(args.unpack()[3:5])
            result = GLib.Variant("(u)", (len(self.alerts),))
        invocation.return_value(result)

    def items(self):
        _, (_, _, children) = self.rpc(self.item, "/MenuBar", MENU, "GetLayout",
                                       "(iias)", (0, -1, []))
        return {properties.get("label"): number for number, properties, _ in children}

    def choose(self, name):
        item = wait_for(lambda: self.items().get(name), name)
        self.rpc(self.item, "/MenuBar", MENU, "Event", "(isvu)",
                 (item, "clicked", GLib.Variant("i", 0), 0))

    def close(self):
        self.loop.quit()
        self.thread.join(timeout=3)
        self.bus.close_sync()


def measure_idle(process, label, seconds):
    if not seconds:
        return
    directory = Path("/proc") / str(process.pid)

    def ticks():
        # Fields 14 and 15 are utime and stime, after the parenthesized command.
        fields = (directory / "stat").read_text().rsplit(")", 1)[1].split()
        return int(fields[11]) + int(fields[12])

    time.sleep(3)
    start = time.monotonic()
    before = ticks()
    time.sleep(seconds)
    elapsed = time.monotonic() - start
    cpu = 100 * (ticks() - before) / os.sysconf("SC_CLK_TCK") / elapsed
    resident = int((directory / "statm").read_text().split()[1]) * os.sysconf("SC_PAGESIZE")
    print(f"{label} over {elapsed:.1f}s, CPU {cpu:.2f}% of one core, "
          f"RSS {resident / (1024 ** 2):.1f} MiB", flush=True)


def verify(process, home, desktop, seconds):
    screen = display.Display()

    def find_window():
        assert process.poll() is None, "Perto exited before opening the window"
        for window in screen.screen().root.query_tree().children:
            if window.get_wm_name() == "Perto" and window.get_attributes().map_state == X.IsViewable:
                return window

    window = wait_for(find_window, "Perto window", 30)
    window.set_input_focus(X.RevertToParent, X.CurrentTime)
    screen.sync()
    wait_for(lambda: desktop.item, "tray registration")
    assert "Abrir Perto" in desktop.items()
    assert "Encerrar observação" not in desktop.items()
    config = home / "config"
    login = config / "autostart/com.verseles.perto.desktop"
    prefs = config / "perto/preferences.json"
    history = config / "perto/activity.json"
    assert not any(p.exists() for p in (login, prefs, history))

    def click(scene, key):
        tree = Path("target/diagnostics") / f"{scene}-light-1024x720.json"
        data = json.loads(tree.read_bytes())
        bounds = next(e["rect"] for e in data["elements"] if e.get("key") == key)
        x, y, w, h = bounds
        assert window.get_geometry().width == 1024 and window.get_geometry().height == 720
        window.warp_pointer(round(x + w / 2), round(y + h / 2))
        screen.sync()
        time.sleep(0.15)
        xtest.fake_input(screen, X.ButtonPress, 1)
        xtest.fake_input(screen, X.ButtonRelease, 1)
        screen.sync()
        time.sleep(0.35)

    def option(name):
        return prefs.exists() and json.loads(prefs.read_bytes())["preferences"]["options"][name]

    time.sleep(0.5)
    measure_idle(process, "Simulation", seconds)
    click("primeiro-uso", "section-options")
    click("opcoes", "login-item")
    wait_for(login.exists, "autostart entry")
    assert str(home / "perto") in login.read_text()
    click("opcoes", "login-item")
    wait_for(lambda: not login.exists(), "autostart removal")
    print("Private XDG autostart enabled and removed", flush=True)
    click("opcoes", "history-enable")
    wait_for(lambda: option("history"), "local history opt-in")
    click("opcoes", "notifications")
    wait_for(lambda: option("notifications"), "notification opt-in")
    assert not history.exists() and not desktop.alerts

    # Both bus addresses point to our private daemon. No BlueZ service exists
    # there. Observation must fail safely, emit one generic alert and stop.
    click("opcoes", "section-device")
    click("primeiro-uso", "observe")
    wait_for(lambda: desktop.alerts, "radio failure notification")
    assert len(desktop.alerts) == 1 and "interrompido" in desktop.alerts[0][1], desktop.alerts
    assert [row["event"] for row in json.loads(history.read_bytes())["entries"]] == [
        "RadioFault", "Started"]
    assert "Retomar monitoramento" not in desktop.items()
    desktop.choose("Encerrar observação")
    wait_for(lambda: "Encerrar observação" not in desktop.items(), "simulation tray state")
    print("Tray, isolated radio failure, notification delivery and activity verified", flush=True)
    # Offer a synthetic paired endpoint on the private bus. No login service
    # or locker is present. The live worker can only preview a departure.
    radio = private_bluez.Radio(desktop)
    click("primeiro-uso", "observe")
    wait_for(lambda: radio.count >= 5, "fresh synthetic advertisements")
    click("observacao", private_bluez.KEY)
    desktop.choose("Pausar monitoramento")
    desktop.choose("Retomar monitoramento")
    wait_for(lambda: "Pausar monitoramento" in desktop.items(), "monitor resumed")
    measure_idle(process, "Read-only with synthetic BlueZ at 2.5 Hz", seconds)
    time.sleep(4)
    radio.dbm = -86
    wait_for(lambda: len(desktop.alerts) >= 2, "read-only prediction", 22)
    assert "teria solicitado" in desktop.alerts[1][1], desktop.alerts
    desktop.choose("Encerrar observação")
    wait_for(lambda: radio.stopped, "discovery shutdown")
    events = [row["event"] for row in json.loads(history.read_bytes())["entries"]]
    assert events[:7] == ["Stopped", "Preview", "Weak", "Resumed", "Paused", "Selected",
                          "Started"], events
    assert len(desktop.alerts) == 2 and private_bluez.ADDRESS not in history.read_text()
    print("Synthetic BlueZ selection, tray pause/resume, preview and shutdown verified", flush=True)
    click("primeiro-uso", "section-options")
    click("opcoes", "history-enable")
    wait_for(lambda: not history.exists() and not option("history"), "activity deletion")
    click("opcoes", "notifications")
    wait_for(lambda: not option("notifications"), "notification opt-out")
    desktop.choose("Sair do Perto")
    assert process.wait(timeout=12) == 0
    print("Privacy opt-out and tray quit verified", flush=True)
    screen.close()


@contextmanager
def private_desktop(home):
    with tarfile.open(dist.DIST / dist.archive_name("linux-x86_64")) as tar:
        tar.extractall(home, filter="data")
    # Launch a private daemon without service activation or external include paths.
    config = home / "test-bus.conf"
    config.write_text(f"""<busconfig>
        <type>session</type><listen>unix:path={home}/bus</listen>
        <policy context="default">
          <allow user="*"/><allow own="*"/><allow send_destination="*"/>
          <allow receive_sender="*"/>
        </policy></busconfig>""")
    with subprocess.Popen(["dbus-daemon", "--nofork", "--print-address=1", f"--config-file={config}"],
                          stdout=subprocess.PIPE, text=True) as daemon:
        try:
            address = daemon.stdout.readline().strip()
            assert address.startswith(f"unix:path={home}/bus")
            desktop = Desktop(address)
            try:
                env = {"PATH": os.environ["PATH"], "LANG": "C.UTF-8", "HOME": str(home),
                       "XDG_RUNTIME_DIR": str(home), "XDG_CONFIG_HOME": str(home / "config"),
                       "XDG_DATA_HOME": str(home / "data"), "XDG_CACHE_HOME": str(home / "cache"),
                       "DBUS_SESSION_BUS_ADDRESS": address, "DBUS_SYSTEM_BUS_ADDRESS": address}
                yield desktop, env
            finally:
                desktop.close()
        finally:
            daemon.terminate()


def run(home, seconds):
    with private_desktop(home) as (desktop, env):
        env.update(DISPLAY=os.environ["DISPLAY"], XAUTHORITY=os.environ["XAUTHORITY"],
                   XDG_SESSION_TYPE="x11", XDG_CURRENT_DESKTOP="GNOME")
        with subprocess.Popen([home / "perto"], env=env, cwd=home) as app:
            try:
                verify(app, home, desktop, seconds)
            finally:
                if app.poll() is None:
                    app.terminate()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--private-display", action="store_true", help=argparse.SUPPRESS)
    parser.add_argument("--idle-seconds", type=int, default=0,
                        help="Measure child CPU and RSS during each idle interval (max 600 s)")
    options = parser.parse_args()
    if not 0 <= options.idle_seconds <= 600:
        parser.error("--idle-seconds must be in 0..600")
    if not options.private_display:
        # Do not send input to an existing display or inherit a desktop session.
        # By default Xvfb resets when its last client leaves, and drops whoever connects then.
        subprocess.run(["xvfb-run", "-a", "-s",
                        "-screen 0 1280x900x24 -nolisten tcp -noreset",
                        sys.executable, __file__, "--private-display", *sys.argv[1:]],
                       env={k: v for k, v in os.environ.items() if k not in
                            {"DISPLAY", "WAYLAND_DISPLAY", "XAUTHORITY", "DBUS_SESSION_BUS_ADDRESS"}},
                       timeout=120 + 2 * options.idle_seconds, check=True)
    else:
        assert "xvfb-run" in os.environ["XAUTHORITY"]
        with tempfile.TemporaryDirectory() as tmp:
            run(Path(tmp), options.idle_seconds)
