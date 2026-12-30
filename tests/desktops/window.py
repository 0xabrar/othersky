"""Fullscreen native target for the disposable session."""
import json
import os
import sys
import time
import gi

gi.require_version('Gtk', '4.0')
gi.require_version('Gdk', '4.0')
gi.require_version("Graphene", "1.0")
from gi.repository import Gdk, Gio, Gtk, Graphene

if not os.environ.get('WAYLAND_DISPLAY') or os.environ.get('GDK_BACKEND') != 'wayland':
    sys.exit('Expected a private Wayland display')


def target(app, monitor, index):
    win = Gtk.ApplicationWindow(application=app, title='Othersky input target')
    win.set_decorated(False)
    pos = [None, None]

    def event(kind, **values):
        print(json.dumps(dict(t=time.monotonic_ns(), screen=index, x=pos[0], y=pos[1],
                              event=kind, **values)), flush=True)

    def move(_, x, y):
        pos[:] = x, y
        event('motion')

    def button(gesture, count, x, y, down):
        pos[:] = x, y
        event('button', down=down, count=count, button=gesture.get_current_button(),
              state=int(gesture.get_current_event_state()))

    def key(_, sym, code, state, down):
        event('key', name=Gdk.keyval_name(sym), down=down, state=int(state))
        return False

    def controller(c):
        c.set_propagation_phase(Gtk.PropagationPhase.CAPTURE)
        win.add_controller(c)
        return c

    controller(Gtk.EventControllerMotion()).connect('motion', move)
    click = controller(Gtk.GestureClick())
    click.set_button(0)
    click.connect('pressed', button, True)
    click.connect('released', button, False)
    keys = controller(Gtk.EventControllerKey())
    keys.connect('key-pressed', key, True)
    keys.connect('key-released', key, False)
    scroll = controller(Gtk.EventControllerScroll.new(Gtk.EventControllerScrollFlags.BOTH_AXES))
    scroll.connect('scroll', lambda _, dx, dy: event('scroll', dx=dx, dy=dy))
    win.connect('notify::is-active', lambda *_: event('focus', active=win.is_active()))
    view = Gtk.TextView()
    view.set_cursor_visible(False)
    view.get_buffer().connect('insert-text', lambda _, at, text, n: event('text', text=text))
    css = Gtk.CssProvider()
    css.load_from_data(b'textview text {background: #204080; color: white;}')
    Gtk.StyleContext.add_provider_for_display(win.get_display(), css, 800)
    overlay = Gtk.Overlay()
    overlay.set_child(view)
    class Markers(Gtk.Widget):
        def do_snapshot(self, snapshot):
            w, h = self.get_width(), self.get_height()
            color = Gdk.RGBA()
            color.parse('#ffcc00' if index == 0 else '#00ff80')
            for x in (.15, .5, .85):
                for y in (.3, .55, .8):
                    rect = Graphene.Rect().init(x*w-16, y*h-16, 32, 32)
                    snapshot.append_color(color, rect)
            event('paint', width=w, height=h)

    markers = Markers()
    markers.set_can_target(False)
    overlay.add_overlay(markers)
    win.set_child(overlay)
    win.fullscreen_on_monitor(monitor)
    win.present()
    view.grab_focus()


def activate(app):
    monitors = Gdk.Display.get_default().get_monitors()
    for i in reversed(range(monitors.get_n_items())):
        target(app, monitors.get_item(i), i)


app = Gtk.Application(application_id=sys.argv[1], flags=Gio.ApplicationFlags.NON_UNIQUE)
app.connect('activate', activate)
app.run([])
