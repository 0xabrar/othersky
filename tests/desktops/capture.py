"""A separate read-only ScreenCast session sees the desktop even when othersky is refused."""
import os
from pathlib import Path
import subprocess as sp
import threading
import time
import dbus
import dbus.mainloop.glib
import gi
from PIL import Image

gi.require_version('Gst', '1.0')
gi.require_version('GstVideo', '1.0')
from gi.repository import GLib, Gst, GstVideo


class Camera:
    def __init__(self):
        dbus.mainloop.glib.DBusGMainLoop(set_as_default=True)
        bus = dbus.SessionBus()
        proxy = bus.get_object('org.freedesktop.portal.Desktop', '/org/freedesktop/portal/desktop')
        self.portal = dbus.Interface(proxy, 'org.freedesktop.portal.ScreenCast')

        def request(method, *args, **options):
            result = []
            loop = GLib.MainLoop()

            def done(code, values):
                result.append((code, values))
                loop.quit()

            token = 'camera' + str(time.monotonic_ns())
            sender = bus.get_unique_name()[1:].replace('.', '_')
            path = f'/org/freedesktop/portal/desktop/request/{sender}/{token}'
            match = bus.add_signal_receiver(done, 'Response', 'org.freedesktop.portal.Request',
                                            path=path)
            try:
                method(*args, dict(handle_token=token, **options))
                timer = GLib.timeout_add_seconds(90, lambda: (loop.quit(), False)[1])
                loop.run()
                if not result:
                    raise TimeoutError('ScreenCast request timed out')
                GLib.source_remove(timer)
                code, values = result[0]
                if code:
                    raise RuntimeError('Recorder sharing was refused')
                return values
            finally:
                match.remove()

        self.request = request
        self.remote = dbus.Interface(proxy, 'org.freedesktop.portal.RemoteDesktop')
        self.session = request(self.portal.CreateSession, session_handle_token='camera')['session_handle']
        request(self.portal.SelectSources, self.session, types=dbus.UInt32(1),
                cursor_mode=dbus.UInt32(2), multiple=False)
        node, _ = request(self.portal.Start, self.session, '')['streams'][0]
        fd = self.portal.OpenPipeWireRemote(self.session, {}).take()
        Gst.init(None)
        self.pipeline = Gst.parse_launch(
            f'pipewiresrc fd={fd} path={node} always-copy=true ! videoconvert ! '
            'video/x-raw,format=RGB ! appsink name=frames sync=false max-buffers=1 drop=true')
        self.sink = self.pipeline.get_by_name('frames')
        self.pipeline.set_state(Gst.State.PLAYING)
        self.latest = None
        self.stop = threading.Event()
        self.recorder = None

    def enable_test_input(self):
        # Separate from both the camera and othersky. This session never requests EIS.
        self.input = self.request(self.remote.CreateSession, session_handle_token='testinput')['session_handle']
        self.request(self.remote.SelectDevices, self.input, types=dbus.UInt32(3))
        grant = self.request(self.remote.Start, self.input, '')
        assert int(grant['devices']) & 3 == 3

    def frame(self):
        sample = self.sink.emit('try-pull-sample', 5*Gst.SECOND if self.latest is None else 0)
        if sample:
            info = GstVideo.VideoInfo.new_from_caps(sample.get_caps())
            size = info.width, info.height
            buf = sample.get_buffer()
            data = buf.extract_dup(0, buf.get_size())
            self.latest = Image.frombytes('RGB', size, data, 'raw', 'RGB', len(data)//size[1])
        if self.latest is None:
            raise RuntimeError('No recorder frame')
        return self.latest

    def record(self, path):
        if os.environ['RECORD'] != '1':
            return
        self.movie = path
        self.encoder = sp.Popen(['ffmpeg', '-loglevel', 'error', '-f', 'rawvideo',
            '-pixel_format', 'rgb24', '-video_size', '1280x720', '-framerate', '10',
            '-i', '-', '-an', '-c:v', 'libx264', '-preset', 'ultrafast', '-pix_fmt', 'yuv420p',
            '-movflags', '+faststart', path], stdin=sp.PIPE)

        def film():
            start = time.monotonic()
            try:
                for i in range(550):
                    if self.stop.wait(max(0, start+i/10-time.monotonic())):
                        break
                    self.encoder.stdin.write(self.frame().resize((1280, 720)).tobytes())
            finally:
                self.encoder.stdin.close()

        self.recorder = threading.Thread(target=film)
        self.recorder.start()

    def close(self):
        self.stop.set()
        if self.recorder:
            self.recorder.join()
        self.pipeline.set_state(Gst.State.NULL)
        if self.recorder:
            assert self.encoder.wait(timeout=10) == 0 and Path(self.movie).stat().st_size > 0
