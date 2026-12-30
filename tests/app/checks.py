"""Assertions on rendered pixels. Never put recognized text in a failure message."""
import io
from pathlib import Path
import os
import subprocess
import time

from PIL import Image, ImageChops, ImageFilter
from Xlib.display import Display


# On this 960 px screen: the sky, its words under it, and a notice under those, all centred.
SKY = (480, 28)
WORDS = 77
NOTICE = 125


def dark(im, x, y):
    return max(im.getpixel((x, y))) < 80


def on(im):
    """The words are always there while it is on, and never while it is off and left alone."""
    # The bare desktop behind it may be black under picom.
    r, g, b = im.getpixel((SKY[0], WORDS - 15))
    return r < g < b < 80


def word(im, expected, width, notice=False):
    x, y = SKY[0] - width // 2, (NOTICE if notice else WORDS) - 13
    crop = im.crop((x, y, x + width, y + 26))
    data = io.BytesIO()
    crop.convert('L').point(lambda v: 255 if v < 145 else 0).resize(
        (width * 3, 78)).save(data, format='PNG')
    result = subprocess.check_output(
        ['tesseract', 'stdin', 'stdout', '--psm', '7'],
        input=data.getvalue(), stderr=subprocess.DEVNULL).decode()
    assert expected in result.strip().replace('’', "'"), 'unexpected status text'


def verify(scene, out):
    def frame(step):
        return Image.open(next(out.glob(f'*-{step}.png')))

    if scene == 'answer':
        def note(step):
            # Stay above the black desktop below the fixture window.
            area = frame(step).crop((255, 190, 476, 326))
            return area.convert('L').point(lambda v: 255 if v < 50 else 0).filter(ImageFilter.MinFilter(9)).getbbox()
        a, b, c = map(note, ('small', 'large', 'red'))
        assert a and b and c and b == c
        assert abs(a[0] - b[0]) < 25 and abs(a[1] - b[1]) < 25
        assert b[2] - b[0] > 1.5 * (a[2] - a[0])
        assert b[3] - b[1] > a[3] - a[1]
        for step in ('large', 'red'):
            rgb = frame(step).crop((310, 245, 450, 310))
            red = sum(r > 175 and g < 120 and b < 120 for r, g, b in rgb.getdata())
            assert red > 150 if step == 'red' else red == 0
    elif scene == 'labels':
        box = (130, 296, 249, 350)
        first = frame('checklist').crop(box)
        assert sum(max(p) < 40 for p in first.getdata()) > 2000
        for step in ('later', 'final'):
            assert ImageChops.difference(first, frame(step).crop(box)).getbbox() is None
    elif scene in ('used', 'expired', 'lost'):
        reason, width = {'used': ('Allowance used up', 151),
                         'expired': ('sign-in expired', 268),
                         'lost': ('Connection lost', 285)}[scene]
        for step in ('end', 'persistent'):
            word(frame(step), reason, width, True)
    elif scene == 'interrupt':
        word(frame('paused'), 'Paused', 59)
        word(frame('stopped'), 'Stopped', 63)
    elif scene in ('task', 'change'):
        word(frame('working' if scene == 'task' else 'change'), 'Fill the field', 105)
    elif scene == 'listen':
        word(frame('connecting'), 'Connecting', 95)
    elif scene in ('block', 'pass'):
        word(frame('checking'), "Checking it's safe", 146)
    elif scene.startswith('stop-'):
        phase, width = {'connecting': ('Connecting', 95), 'working': ('Fill the field', 105),
                        'checking': ("Checking it's safe", 146), 'question': ('Your turn', 77),
                        'listening': ('Listening', 74)}[scene[5:]]
        word(frame('stop'), phase, width)
        for step in ('off-again', 'end'):
            assert not on(frame(step))


def input_state():
    d = Display()
    try:
        d.xfixes_query_version()
        cursor = d.xfixes_get_cursor_image(d.screen().root)
        return any(d.query_keymap()), any(pixel >> 24 for pixel in cursor.cursor_image)
    finally:
        d.close()


def measure(app, phase):
    proc = Path('/proc') / str(app.pid)
    hz = os.sysconf('SC_CLK_TCK')
    def ticks():
        fields = (proc / 'stat').read_text().rsplit(')', 1)[1].split()
        return int(fields[11]) + int(fields[12])
    start = time.monotonic()
    before = ticks()
    samples = []
    for second in range(1, 61):
        time.sleep(max(0, start + second - time.monotonic()))
        assert app.poll() is None
        samples.append(int((proc / 'statm').read_text().split()[1]) * os.sysconf('SC_PAGE_SIZE') / 2**20)
    cpu = 100 * (ticks() - before) / hz / (time.monotonic() - start)
    print(f'{phase} CPU {cpu:.2f}% of one core, RSS mean {sum(samples)/60:.1f} MiB, peak {max(samples):.1f} MiB', flush=True)
