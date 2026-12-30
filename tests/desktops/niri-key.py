#!/usr/bin/python3
"""Send a shortcut through the outer seat with real evdev key numbers.

wtype assigns temporary keycodes. Niri's nested backend interprets them
using its own keymap, and its inner virtual keyboard bypasses bindings.
"""
import array
import ctypes as c
import os
import socket
import struct
import sys
import time
from evdev import ecodes


def words(*args):
    return struct.pack(f'={len(args)}I', *args)


def send(obj, opcode, data=b''):
    sock.sendall(words(obj, (len(data)+8) << 16 | opcode) + data)


def sync(callback):
    send(1, 0, words(callback))
    while True:
        obj, header = struct.unpack('=II', sock.recv(8, socket.MSG_WAITALL))
        body = sock.recv((header >> 16) - 8, socket.MSG_WAITALL)
        if obj == callback:
            return
        if obj == 1 and not header & 65535:
            raise RuntimeError(body)
        if obj == 2 and not header & 65535:
            size, = struct.unpack('=I', body[4:8])
            interface = body[8:8+size-1]
            if interface == b'zwp_virtual_keyboard_manager_v1':
                send(2, 0, body[:-4] + words(1, 4))
            if interface == b'wl_seat':
                send(2, 0, body[:-4] + words(1, 5))


def key(code, down, mask):
    send(6, 1, words(int(time.monotonic()*1000) % 2**32, code, down))
    send(6, 2, words(mask, 0, 0, 0))
    time.sleep(.06)


sock = socket.socket(socket.AF_UNIX)
sock.settimeout(3)
sock.connect(os.path.join(os.environ['XDG_RUNTIME_DIR'], 'wayland-1'))
send(1, 1, words(2))
sync(3)
send(4, 0, words(5, 6))
lib = c.CDLL('libxkbcommon.so.0')
lib.xkb_context_new.restype = lib.xkb_keymap_new_from_names.restype = c.c_void_p
lib.xkb_keymap_get_as_string.restype = c.c_char_p
context = c.c_void_p(lib.xkb_context_new(0))
keymap = c.c_void_p(lib.xkb_keymap_new_from_names(context, None, 0))
data = lib.xkb_keymap_get_as_string(keymap, 1) + b'\0'
fd = os.memfd_create('keymap')
os.write(fd, data)
sock.sendmsg([words(6, 16 << 16, 1, len(data))],
             [(socket.SOL_SOCKET, socket.SCM_RIGHTS, array.array('i', [fd]))])
sync(7)
# Initialize the nested seat before the chord.
key(42, 1, 1)
key(42, 0, 0)
modifiers = {'shift': (42, 1), 'ctrl': (29, 4), 'alt': (56, 8), 'super': (125, 64)}
*mods, name = sys.argv[1].lower().split('+')
keys = [modifiers[m] for m in mods] + [(ecodes.ecodes['KEY_' + name.upper()], 0)]
mask = 0
for code, bit in keys:
    mask |= bit
    key(code, 1, mask)
time.sleep(float(sys.argv[2]))
for code, bit in reversed(keys):
    mask &= ~bit
    key(code, 0, mask)
sync(8)
