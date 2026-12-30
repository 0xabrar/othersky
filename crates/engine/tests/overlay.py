"""Show the app-side ink raster on the private screen for the pixel checks."""
import sys
import tkinter as tk

root = tk.Tk()
root.overrideredirect(True)
root.geometry("+0+0")
label = tk.Label(root, borderwidth=0, highlightthickness=0)
label.pack()
while data := sys.stdin.buffer.read(960 * 600 * 3):
    image = tk.PhotoImage(data=b"P6\n960 600\n255\n" + data, format="PPM")
    label.configure(image=image)
    root.update()
