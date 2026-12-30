"""Produce a gated Wayland pretend scene for a 1280 x 720 video frame."""
import argparse
import json
import math

steps = []


def command(name, ok=True, **fields):
    steps.append(dict(id=f'{name}-{len(steps)}', ok=ok,
                      command=dict(type='computer.' + name, **fields)))


def move(x, y):
    command('move', x=x, y=y)


def click(x, y):
    command('click', x=x, y=y)


def drag(x, y, u, v, ok=True):
    command('drag', ok, **{'from': dict(x=x, y=y), 'to': dict(x=u, y=v)})


def stroke():
    for i in range(49):
        angle = math.tau * i / 48
        yield round(265 + 87 * math.cos(angle)), round(360 + 87 * math.sin(angle))
    for i in range(1, 49):
        yield 352 + i * 8, round(360 + 60 * math.sin(math.tau * i / 24))


def draw():
    command('press', key='F6')
    steps.append(400)
    points = stroke()
    x, y = next(points)
    command('hold', button='left', x=x, y=y)
    for x, y in points:
        move(x, y)
    command('release', button='left')
    # Inkscape may default to a filled path. Set a black outline, then clear the fill.
    command('hold', key='shift')
    click(45, 657)
    command('release', key='shift')
    click(16, 660)
    command('press', key='escape')
    move(760, 240)
    steps.append('stroke')


def rectangle():
    command('press', key='escape')
    command('press', key='F4')
    steps.append(300)
    click(387, 657)
    drag(380, 240, 510, 300)
    steps.append('rectangle')
    command('press', key='F1')
    steps.append(400)
    drag(430, 270, 560, 380)
    steps.append('moved')
    command('drag', **{'from': 'red-rectangle-handle', 'to': dict(x=715, y=487)})
    steps.append('resized')
    command('hotkey', keys=['ctrl', 'z'])
    steps.append('undone')


def settings():
    move(640, 30)
    steps.append(700)
    click(696, 77)
    steps.append('home')
    click(734, 370)
    steps.append(400)
    click(767, 370)
    steps.append('large')
    click(460, 136)
    steps.append(300)
    click(530, 512)
    steps.append(400)
    click(767, 370)
    steps.append('fastest')
    click(814, 137)
    steps.append(600)
    move(305, 345)
    steps.append('continued')
    steps.append(dict(settings=dict(replySize=24, mouseSpeed='fastest')))


def protected(points):
    for x, y in points:
        command('click', False, x=x, y=y)
        drag(x, y, 320, 465, False)
        drag(320, 465, x, y, False)
        command('scroll', False, x=x, y=y, dy=-80)
        command('press', False, key='a')


def question():
    command('confirm', False, title='Continue?')
    steps.extend([1300, 'question'])
    protected([(640, 125)])
    steps.extend([1500, 'deny'])


def long_drag():
    command('press', key='F6')
    steps.append(400)
    command('hold', button='left', x=240, y=460)
    for i in range(1, 21):
        move(240 + i * 20, 460)
        steps.append(250)
    command('release', button='left')
    steps.append('long')
    drag(380, 260, 670, 10)
    steps.append('across')


def split():
    """An editor on the left half, a drawing app with a pencil and a text field on the right."""
    click(320, 400)
    command('text', text='left one ')
    steps.append('left')
    command('hold', button='left', x=780, y=360)
    for x in range(800, 1101, 20):
        move(x, 360)
    command('release', button='left')
    steps.append('right')
    click(320, 400)
    command('text', text='left two')
    steps.append('back')
    command('hotkey', keys=['ctrl', 'a'])
    command('hotkey', keys=['ctrl', 'c'])
    click(960, 560)
    command('hotkey', keys=['ctrl', 'v'])
    steps.append('pasted')


def interrupt():
    command('press', key='F6')
    command('hold', button='left', x=250, y=340)
    for x in range(260, 410, 10):
        move(x, 340)
    steps.append('takeover')
    steps.append(1600)  # The pointer is available again after 1.5 seconds of stillness.
    move(740, 340)


scenes = {
    'interrupt': interrupt, 'split': split, 'settings': settings, 'question': question, 'long': long_drag,
    'personal': lambda: protected([(572,220), (785,365), (460,136), (814,136)]),
    'account': lambda: protected([(779,195), (804,286), (804,339), (795,402), (460,136), (814,136)]),
    'entry': lambda: protected([(590,77)]),
    'draw': draw, 'rectangle': rectangle}
if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('scene', choices=scenes)
    scenes[parser.parse_args().scene]()
    print(json.dumps(steps))
