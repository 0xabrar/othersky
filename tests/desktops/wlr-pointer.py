#!/usr/bin/python3
"""Independent absolute pointer for a private headless compositor."""
import os
import socket
import struct
import sys
import time


def words(*values):
    return struct.pack(f'={len(values)}I', *values)


def send(obj, opcode, body=b''):
    client.sendall(words(obj, (len(body) + 8) << 16 | opcode) + body)


def sync(callback):
    send(1, 0, words(callback))
    while True:
        obj, header = struct.unpack('=II', client.recv(8, socket.MSG_WAITALL))
        body = client.recv((header >> 16) - 8, socket.MSG_WAITALL)
        if obj == callback:
            return
        if header & 65535:
            continue
        if obj == 1:
            raise RuntimeError(body)
        if obj == 2:
            _, size = struct.unpack('=II', body[:8])
            if body[8:8+size-1] == b'zwlr_virtual_pointer_manager_v1':
                send(2, 0, body[:-4] + words(1, 4))


def frame(opcode, *values):
    send(5, opcode, words(int(time.monotonic() * 1000) % 2**32, *values))
    send(5, 4)


def move(x, y):
    frame(1, x, y, width, height)


width, height = map(int, sys.argv[1:3])
action = sys.argv[3]
x, y, *end = map(int, sys.argv[4:])
if action in ('human', 'takeover'):
    from evdev import UInput, ecodes as ec

    mouse = UInput({ec.EV_REL: [ec.REL_X, ec.REL_Y],
                    ec.EV_KEY: [ec.BTN_LEFT, ec.BTN_RIGHT, ec.BTN_MIDDLE]},
                   name='othersky-test-mouse', devnode=os.getenv('TEST_UINPUT', '/dev/uinput'))
    time.sleep(1.3)  # Let the app discover the new device.
    if action == 'takeover':
        mouse.write(ec.EV_REL, ec.REL_X, 60)
        mouse.syn()
        time.sleep(.2)
        sys.exit()

with socket.socket(socket.AF_UNIX) as client:
    client.settimeout(3)
    client.connect(os.path.join(os.environ['XDG_RUNTIME_DIR'], os.environ['WAYLAND_DISPLAY']))
    send(1, 1, words(2))  # wl_display.get_registry
    sync(3)
    send(4, 0, words(0, 5))  # create_virtual_pointer on the default seat
    move(x, y)
    sync(6)
    if action == 'park':
        time.sleep(86400)
        sys.exit()
    if action != 'move':
        time.sleep(1.1)
        button = 273 if action == 'right' else 272
        if action == 'human':
            mouse.write(ec.EV_KEY, button, 1)
            mouse.syn()
            time.sleep(.02)
        frame(2, button, 1)
        time.sleep(.055)
        if action == 'drag':
            u, v = end
            for i in range(1, 31):
                move(round(x + (u-x)*i/30), round(y + (v-y)*i/30))
                time.sleep(float(os.getenv('STEP_TIME', '.016')))
            time.sleep(.08)
        frame(2, button, 0)
        if action == 'human':
            mouse.write(ec.EV_KEY, button, 0)
            mouse.syn()
        sync(7)
        time.sleep(.18)
