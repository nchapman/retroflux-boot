"""Exercise the native Bluetooth CLI against a private, stateful org.bluez."""

import json
import os
import subprocess
import sys
from threading import Thread

from gi.repository import Gio, GLib

V = GLib.Variant
ADAPTER = "/org/bluez/hci0"
MAC = "AA:BB:CC:DD:EE:FF"
DEVICE = ADAPTER + "/dev_" + MAC.replace(":", "_")
NAME = 'Buds "L" \\ R\n\t\x01 🎧'
ADAPTER_IF = "org.bluez.Adapter1"
DEVICE_IF = "org.bluez.Device1"
PROPERTIES = "org.freedesktop.DBus.Properties"


class BlueZ:
    def __init__(self):
        self.adapter = {"Powered": V("b", True)}
        self.device = {
            "Address": V("s", MAC), "Alias": V("s", NAME),
            "Paired": V("b", False), "Trusted": V("b", False),
            "Connected": V("b", False),
            "UUIDs": V("as", ["0000110b-0000-1000-8000-00805f9b34fb"]),
        }
        self.objects = {ADAPTER: {ADAPTER_IF: self.adapter}}
        self.agent = self.scanner = None
        self.ignore_power = self.ignore_disconnect = self.fail_connect = False
        self.errors = []
        self.legacy = False
        self.pcm = {"Device": V("o", DEVICE), "Transport": V("s", "A2DP-source"), "Mode": V("s", "sink")}

    def dispatch(self, connection, path, interface, method, args, sender):
        if (path, interface, method) == ("/", "org.freedesktop.DBus.ObjectManager", "GetManagedObjects"):
            return V("(a{oa{sa{sv}}})", (self.objects,))
        if path == "/org/bluealsa":
            if method == "GetManagedObjects" and not self.legacy:
                return V("(a{oa{sa{sv}}})", ({"/org/bluealsa/pcm": {"org.bluealsa.PCM1": self.pcm}},))
            if interface == "org.bluealsa.Manager1" and method == "GetPCMs" and self.legacy:
                return V("(a{oa{sv}})", ({"/org/bluealsa/pcm": self.pcm},))
        if interface == PROPERTIES:
            props = self.objects[path][args[0]]
            if method == "Get":
                return V("(v)", (props[args[1]],))
            if method == "Set":
                key, value = args[1:]
                assert (path, key) in ((ADAPTER, "Powered"), (DEVICE, "Trusted"))
                assert isinstance(value, bool)
                if key != "Powered" or not self.ignore_power:
                    props[key] = V("b", value)
                return
        if (path, interface) == (ADAPTER, ADAPTER_IF):
            if method == "StartDiscovery":
                assert self.scanner is None
                self.scanner = sender
                self.objects[DEVICE] = {DEVICE_IF: self.device}
                return
            if method == "StopDiscovery":
                assert self.scanner == sender
                self.scanner = None
                return
            if method == "RemoveDevice":
                assert args == (DEVICE,)
                del self.objects[DEVICE]
                return
        if (path, interface) == ("/org/bluez", "org.bluez.AgentManager1"):
            if method == "RegisterAgent":
                assert args[1] == "NoInputNoOutput"
                self.agent = (sender, args[0])
                return
            if method == "UnregisterAgent":
                assert self.agent == (sender, args[0])
                self.agent = None
                return
        if (path, interface) == (DEVICE, DEVICE_IF) and path in self.objects:
            if method == "Pair":
                assert self.agent and self.agent[0] == sender
                self.check_agent(connection)
                self.device["Paired"] = V("b", True)
                return
            if method in ("Connect", "Disconnect"):
                if method == "Connect" or not self.ignore_disconnect:
                    self.device["Connected"] = V("b", method == "Connect")
                return
        raise AssertionError((path, interface, method, args))

    def check_agent(self, connection):
        def authorize(device):
            connection.call_sync(*self.agent, "org.bluez.Agent1", "RequestAuthorization",
                                 V("(o)", (device,)), None, Gio.DBusCallFlags.NONE, 3000, None)

        authorize(DEVICE)
        try:
            authorize(ADAPTER + "/dev_00_11_22_33_44_55")
        except GLib.Error as exc:
            assert Gio.DBusError.get_remote_error(exc) == "org.bluez.Error.Rejected", exc
        else:
            raise AssertionError("agent authorized an unrelated device")

    # Handle calls directly without introspection. Pair must leave Gio's I/O
    # thread free to receive replies from the CLI's agent.
    def handle(self, connection, message, incoming, _):
        if not incoming or message.get_message_type() != Gio.DBusMessageType.METHOD_CALL:
            return message
        if message.get_member() == "Pair":
            Thread(target=self.reply, args=(connection, message)).start()
        else:
            self.reply(connection, message)
        return None

    def reply(self, connection, message):
        method = message.get_member()
        if method == "GetManagedObjects" and message.get_path() == "/org/bluealsa" and self.legacy:
            reply = message.new_method_error_literal("org.freedesktop.DBus.Error.UnknownMethod", "Legacy")
        elif method == "Connect" and self.fail_connect:
            self.fail_connect = False
            reply = message.new_method_error_literal("org.bluez.Error.Failed", "Unavailable")
        else:
            try:
                body = message.get_body()
                result = self.dispatch(connection, message.get_path(), message.get_interface(), method,
                                       body.unpack() if body else (), message.get_sender())
                reply = message.new_method_reply()
                if result is not None:
                    reply.set_body(result)
            except Exception as exc:
                self.errors.append(exc)
                reply = message.new_method_error_literal("org.bluez.Error.Failed", repr(exc))
        connection.send_message(reply, Gio.DBusSendMessageFlags.NONE)


def exercise(bluez):
    def run(*args, error=0):
        result = subprocess.run([sys.argv[1], *args], capture_output=True, timeout=15)
        if bluez.errors:
            raise bluez.errors[0]
        assert result.returncode == error, result
        if error:
            assert not result.stdout and result.stderr, result
        return result.stdout.strip()

    def check(*args, paired=False, connected=False, audio=True):
        status = json.loads(run(*args))
        assert status["enabled"] is True, status
        device, = status["devices"]
        assert device["address"] == MAC and device["name"] == NAME, device
        assert device["audio"] is audio and device["paired"] is paired, device
        assert device["trusted"] is paired and device["connected"] is connected, device

    for args in [(), ("unknown",), ("status", MAC), ("pair",), ("power", "yes"),
                 ("connect", "AA:BB:CC:DD:EE:GG"), ("forget", MAC, MAC)]:
        run(*args, error=2)

    assert json.loads(run("status"))["devices"] == []
    assert run("powered") == b"true"
    run("power", "false")
    assert run("powered") == b"false"
    assert json.loads(run("status"))["enabled"] is False
    bluez.ignore_power = True
    run("power", "true", error=1)
    bluez.ignore_power = False
    run("power", "true")
    assert run("powered") == b"true"

    check("scan")
    assert bluez.scanner is None
    assert run("kind", MAC) == b"audio"
    assert run("menu").decode() == f'n{MAC}=Available  Buds "L" \\ R    🎧  (EE:FF)'
    run("connect", MAC, error=1)
    check("pair", MAC.lower(), paired=True, connected=True)
    for bluez.legacy in (False, True):
        run("wait-audio")
        run("route", MAC)
        bluez.pcm["Mode"] = V("s", "source")
        run("route", MAC, error=1)
        bluez.pcm["Mode"] = V("s", "sink")
    run("disconnect", MAC.replace(":", "_"), error=2)
    bluez.ignore_disconnect = True
    run("disconnect", MAC, error=1)
    bluez.ignore_disconnect = False
    check("disconnect", MAC, paired=True)
    run("route", MAC, error=1)
    bluez.device["Trusted"] = V("b", False)
    run("resume", MAC, error=1)
    assert not bluez.device["Trusted"].unpack()
    bluez.fail_connect = True
    run("connect", MAC, error=1)
    assert not bluez.fail_connect
    check("connect", MAC, paired=True, connected=True)
    check("disconnect", MAC, paired=True)
    check("resume", MAC, paired=True, connected=True)
    bluez.device["UUIDs"] = V("as", ["00001124-0000-1000-8000-00805f9b34fb"])
    check("status", paired=True, connected=True, audio=False)
    assert run("kind", MAC) == b"input"
    assert json.loads(run("forget", MAC))["devices"] == []
    assert DEVICE not in bluez.objects
    run("pair", MAC, error=1)
    del bluez.objects[ADAPTER]
    run("status", error=1)


def main():
    bus = Gio.TestDBus.new(Gio.TestDBusFlags.NONE)
    bus.up()
    try:
        address = bus.get_bus_address()
        os.environ["DBUS_SYSTEM_BUS_ADDRESS"] = address
        flags = Gio.DBusConnectionFlags
        connection = Gio.DBusConnection.new_for_address_sync(
            address, flags.AUTHENTICATION_CLIENT | flags.MESSAGE_BUS_CONNECTION, None, None)
        bluez = BlueZ()
        connection.add_filter(bluez.handle, None)
        for service in ("org.bluez", "org.bluealsa"):
            result = connection.call_sync(
                "org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus",
                "RequestName", V("(su)", (service, 0)), None, Gio.DBusCallFlags.NONE, 3000, None)
            assert result.unpack() == (1,)
        exercise(bluez)
        print("BlueZ helper tests passed")
    finally:
        bus.down()


if __name__ == "__main__":
    main()
