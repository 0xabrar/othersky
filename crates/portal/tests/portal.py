"""Only the portal methods exercised in private.rs, on its own D-Bus."""
import os
import subprocess
import sys

import dbus
import dbus.service
from dbus.mainloop.glib import DBusGMainLoop
from gi.repository import GLib

DBusGMainLoop(set_as_default=True)
bus = dbus.SessionBus()
name = dbus.service.BusName("org.freedesktop.portal.Desktop", bus)
base = "/org/freedesktop/portal/desktop"
rd = "org.freedesktop.portal.RemoteDesktop"
sc = "org.freedesktop.portal.ScreenCast"
mode = os.environ["OTHERSKY_FAKE_PORTAL"]


class Request(dbus.service.Object):
    @dbus.service.signal("org.freedesktop.portal.Request", signature="ua{sv}")
    def Response(self, code, values):
        pass


class Session(dbus.service.Object):
    @dbus.service.signal("org.freedesktop.portal.Session", signature="a{sv}")
    def Closed(self, details):
        pass


class Portal(dbus.service.Object):
    starts = 0

    @dbus.service.method(dbus.PROPERTIES_IFACE, in_signature="ss", out_signature="v")
    def Get(self, interface, prop):
        return dbus.UInt32(2 if interface == rd else 5)

    @dbus.service.method(dbus.PROPERTIES_IFACE, in_signature="s", out_signature="a{sv}")
    def GetAll(self, interface):
        return {"version": self.Get(interface, "version")}

    def reply(self, opts, values, code=0):
        path = f"{base}/request/{self.client}/{opts['handle_token']}"
        request = Request(bus, path)
        GLib.idle_add(request.Response, code, values)
        return path

    @dbus.service.method(rd, in_signature="a{sv}", out_signature="o", sender_keyword="sender")
    def CreateSession(self, opts, sender):
        self.client = sender[1:].replace(".", "_")
        path = f"{base}/session/{self.client}/{opts['session_handle_token']}"
        self.session = Session(bus, path)
        return self.reply(opts, {"session_handle": dbus.String(path)})

    @dbus.service.method(rd, in_signature="oa{sv}", out_signature="o")
    def SelectDevices(self, session, opts):
        assert opts["types"] == 3
        self.remembered = "restore_token" in opts
        return self.reply(opts, {})

    @dbus.service.method(sc, in_signature="oa{sv}", out_signature="o")
    def SelectSources(self, session, opts):
        assert opts["types"] == 1 and not opts["multiple"]
        # 2 paints the pointer into the picture, and 4 only says where it is.
        assert opts["cursor_mode"] == (2 if mode == "drawn" else 4)
        return self.reply(opts, {})

    @dbus.service.method(rd, in_signature="osa{sv}", out_signature="o")
    def Start(self, session, parent, opts):
        self.starts += 1
        if mode == "refuse":
            return self.reply(opts, {}, 1)
        props = {"position": dbus.Struct((-640, 0), signature="ii"),
                 "size": dbus.Struct((640, 480), signature="ii")}
        streams = dbus.Array([(dbus.UInt32(31), props)], signature="(ua{sv})")
        # GNOME 48 with a remembered screen that is gone.
        if self.remembered and mode == "gone":
            streams = dbus.Array([], signature="(ua{sv})")
        return self.reply(opts, {"devices": dbus.UInt32(0), "streams": streams})

    @dbus.service.method(sc, in_signature="oa{sv}", out_signature="h")
    def OpenPipeWireRemote(self, session, opts):
        GLib.timeout_add(300, self.session.Closed, {})
        with open(os.devnull, "rb") as empty:
            return dbus.types.UnixFd(empty.fileno())


portal = Portal(bus, base)
child = subprocess.Popen([sys.argv[1], "--ignored", "--exact", "private_bus"])
loop = GLib.MainLoop()


def finished():
    if child.poll() is None:
        return True
    loop.quit()
    return False


GLib.timeout_add(25, finished)
GLib.timeout_add_seconds(8, loop.quit)
loop.run()
if child.poll() is None:
    child.kill()
    child.wait()
# The person is asked again if the remembered screen is gone, or is another one now.
assert child.returncode == 0 and portal.starts == (2 if mode in ("gone", "other") else 1)
