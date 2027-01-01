"""Own org.bluez on the container's system bus. The probe sets the signal level."""

from pathlib import Path
import sys

from gi.repository import Gio, GLib

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import private_bluez  # noqa: E402

LEVEL = Path("/tmp/perto-rssi")


class Bus:
    bus = Gio.bus_get_sync(Gio.BusType.SYSTEM)

    def rpc(self, dest, path, iface, method, signature, args):
        return self.bus.call_sync(dest, path, iface, method, GLib.Variant(signature, args),
                                  None, Gio.DBusCallFlags.NONE, 3000, None).unpack()


def refresh():
    try:
        radio.dbm = int(LEVEL.read_text())
    except (OSError, ValueError):
        pass
    return True


LEVEL.write_text("-45")
LEVEL.chmod(0o666)
radio = private_bluez.Radio(Bus())
GLib.timeout_add(100, refresh)
GLib.MainLoop().run()
