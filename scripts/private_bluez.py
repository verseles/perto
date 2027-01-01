"""Minimal BlueZ test peer for the desktop harness's isolated, non-activating bus."""

from gi.repository import Gio, GLib

MANAGED = "org.freedesktop.DBus.ObjectManager"
ADAPTER = "org.bluez.Adapter1"
DEVICE = "org.bluez.Device1"
PATH = "/org/bluez/hci0"
ADDRESS = "AB:00:00:00:00:10"
ENDPOINT = f"{PATH}/dev_{ADDRESS.replace(':', '_')}"
KEY = f"ble-{int(ADDRESS.replace(':', ''), 16)}"
XML = """<node>
<interface name="org.freedesktop.DBus.ObjectManager">
  <method name="GetManagedObjects"><arg type="a{oa{sa{sv}}}" direction="out"/></method>
</interface>
<interface name="org.bluez.Adapter1">
  <method name="SetDiscoveryFilter"><arg type="a{sv}" direction="in"/></method>
  <method name="StartDiscovery"/>
  <method name="StopDiscovery"/>
  <property name="Powered" type="b" access="read"/>
  <property name="Discovering" type="b" access="read"/>
</interface>
</node>"""


class Radio:
    def __init__(self, desktop):
        self.bus = desktop.bus
        self.discovery = False
        self.stopped = False
        self.count = 0
        self.dbm = -49
        self.node = Gio.DBusNodeInfo.new_for_xml(XML)
        for iface, path in [(MANAGED, "/"), (ADAPTER, PATH)]:
            self.bus.register_object(path, self.node.lookup_interface(iface), self.call,
                                     self.property, None)
        result = desktop.rpc("org.freedesktop.DBus", "/org/freedesktop/DBus",
                             "org.freedesktop.DBus", "RequestName", "(su)", ("org.bluez", 4))
        assert result == (1,), result

    def property(self, _bus, _sender, _path, _iface, name):
        return GLib.Variant("b", name == "Powered" or self.discovery)

    def call(self, _bus, _sender, _path, _iface, method, args, invocation):
        result = None
        if method == "GetManagedObjects":
            device = {
                "Address": GLib.Variant("s", ADDRESS),
                "AddressType": GLib.Variant("s", "public"),
                "Paired": GLib.Variant("b", True),
                "Alias": GLib.Variant("s", "Exemplo de teste · Relógio"),
                "Adapter": GLib.Variant("o", PATH),
            }
            objects = {PATH: {ADAPTER: {"Powered": GLib.Variant("b", True)}},
                       ENDPOINT: {DEVICE: device}}
            result = GLib.Variant("(a{oa{sa{sv}}})", (objects,))
        elif method == "SetDiscoveryFilter":
            assert args.unpack() == ({"Transport": "le", "DuplicateData": True},)
        elif method == "StartDiscovery":
            self.discovery = True
            GLib.timeout_add(400, self.advertise)
        elif method == "StopDiscovery":
            self.discovery = False
            self.stopped = True
        invocation.return_value(result)

    def advertise(self):
        if not self.discovery:
            return False
        props = {"RSSI": GLib.Variant("n", self.dbm)}
        self.bus.emit_signal(None, ENDPOINT, "org.freedesktop.DBus.Properties",
                             "PropertiesChanged", GLib.Variant("(sa{sv}as)", (DEVICE, props, [])))
        self.count += 1
        return True
