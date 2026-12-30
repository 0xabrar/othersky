import dbus, dbus.service, dbus.mainloop.glib, time
from gi.repository import GLib

dbus.mainloop.glib.DBusGMainLoop(set_as_default=True)
bus = dbus.SystemBus()
session = dbus.SessionBus()
L = 'org.freedesktop.login1'
M = L + '.Manager'
S = L + '.Session'
P = 'org.freedesktop.DBus.Properties'
G = 'org.gnome.DisplayManager'
PS = 'org.gnome.SessionManager.Presence'
path = '/org/freedesktop/login1/session/c1'
names = [dbus.service.BusName(n, bus) for n in (L, G)]


def log(*a):
    print('SERVICE', int(time.time() * 1000), *a, flush=True)


class Props(dbus.service.Object):
    @dbus.service.method(P, in_signature='ss', out_signature='v')
    def Get(self, i, k):
        return self.GetAll(i)[k]

    @dbus.service.method(P, in_signature='s', out_signature='a{sv}')
    def GetAll(self, i):
        return self.props

    @dbus.service.signal(P, signature='sa{sv}as')
    def PropertiesChanged(self, i, changed, invalid):
        pass


class Manager(Props):
    props = {}

    @dbus.service.method(M, in_signature='s', out_signature='o')
    def GetSession(self, id):
        return path

    @dbus.service.method(M, in_signature='s')
    def LockSession(self, id):
        sess.Lock()

    @dbus.service.method(M, in_signature='s')
    def UnlockSession(self, id):
        sess.Unlock()

    @dbus.service.method(M, in_signature='b')
    def Sleep(self, v):
        self.PrepareForSleep(v)

    @dbus.service.signal(M, signature='b')
    def PrepareForSleep(self, v):
        log('sleep', bool(v))


class Sess(Props):
    props = {
        'Id': 'c1',
        'Active': True,
        'LockedHint': False,
        'Type': 'wayland',
        'Class': 'user',
        'State': 'active',
        'Remote': False,
    }

    @dbus.service.method(S, in_signature='b')
    def SetLockedHint(self, v):
        log('LockedHint', bool(v))
        self.props['LockedHint'] = v
        self.PropertiesChanged(S, {'LockedHint': v}, [])

    @dbus.service.signal(S)
    def Lock(self):
        log('Lock')

    @dbus.service.signal(S)
    def Unlock(self):
        log('Unlock')


class Gdm(Props):
    props = {'Version': '48.0'}

    @dbus.service.method(G + '.Manager', in_signature='a{sv}')
    def RegisterSession(self, args):
        pass


class Presence(Props):
    props = {'status': dbus.UInt32(0)}

    @dbus.service.method(PS, in_signature='u')
    def SetStatus(self, s):
        self.StatusChanged(s)

    @dbus.service.signal(PS, signature='u')
    def StatusChanged(self, s):
        log('status', s)


class Inhibit(Props):
    props = {}

    @dbus.service.method('org.gnome.SessionManager', in_signature='susu', out_signature='u')
    def Inhibit(self, a, x, r, f):
        log('Inhibit', a, f)
        return 34

    @dbus.service.method('org.gnome.SessionManager', in_signature='u')
    def Uninhibit(self, cookie):
        log('Uninhibit')


inhibitor = Inhibit(session, '/org/gnome/SessionManager')
mgr = Manager(bus, '/org/freedesktop/login1')
sess = Sess(bus, path)
gdm = Gdm(bus, '/org/gnome/DisplayManager/Manager')
presence = Presence(session, '/org/gnome/SessionManager/Presence')
pn = dbus.service.BusName('org.gnome.SessionManager', session)
log('ready')
GLib.MainLoop().run()
