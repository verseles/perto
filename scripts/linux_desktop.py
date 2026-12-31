"""Exercise the extracted Linux app with a private display, bus and home directory."""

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


def verify(process, home, desktop):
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
    click("primeiro-uso", "section-options")
    click("opcoes", "history-enable")
    wait_for(lambda: not history.exists() and not option("history"), "activity deletion")
    click("opcoes", "notifications")
    wait_for(lambda: not option("notifications"), "notification opt-out")
    desktop.choose("Sair do Perto")
    assert process.wait(timeout=12) == 0
    print("Privacy opt-out and tray quit verified", flush=True)
    screen.close()


def run(home):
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
                env = {"PATH": os.environ["PATH"], "DISPLAY": os.environ["DISPLAY"],
                       "XAUTHORITY": os.environ["XAUTHORITY"], "HOME": str(home),
                       "XDG_RUNTIME_DIR": str(home), "XDG_CONFIG_HOME": str(home / "config"),
                       "XDG_DATA_HOME": str(home / "data"), "XDG_CACHE_HOME": str(home / "cache"),
                       "DBUS_SESSION_BUS_ADDRESS": address, "DBUS_SYSTEM_BUS_ADDRESS": address,
                       "XDG_SESSION_TYPE": "x11", "LANG": "C.UTF-8"}
                with subprocess.Popen([home / "perto"], env=env, cwd=home) as app:
                    try:
                        verify(app, home, desktop)
                    finally:
                        if app.poll() is None:
                            app.terminate()
            finally:
                desktop.close()
        finally:
            daemon.terminate()


if __name__ == "__main__":
    if len(sys.argv) == 1:
        # Do not send input to an existing display or inherit a desktop session.
        subprocess.run(["xvfb-run", "-a", "-s", "-screen 0 1280x900x24 -nolisten tcp",
                        sys.executable, __file__, "--private-display"],
                       env={k: v for k, v in os.environ.items() if k not in
                            {"DISPLAY", "WAYLAND_DISPLAY", "XAUTHORITY", "DBUS_SESSION_BUS_ADDRESS"}},
                       timeout=100, check=True)
    elif sys.argv[1:] == ["--private-display"]:
        assert "xvfb-run" in os.environ["XAUTHORITY"]
        with tempfile.TemporaryDirectory() as tmp:
            archive = dist.DIST / dist.archive_name("linux-x86_64")
            with tarfile.open(archive) as tar:
                tar.extractall(tmp, filter="data")
            run(Path(tmp))
    else:
        raise SystemExit("Run without arguments")
