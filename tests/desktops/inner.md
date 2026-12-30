# A desktop inside the test VM

Only on a disposable Debian amd64 VM with KVM, 8 GB RAM and 16 GB free.
The guest has **no network**, passwordless test users and a root command
channel through the shared directory. Keep other users and private files out.
Use one guest at a time. Never use a real account.

## Start the saved computer

On vm-10d356 the Debian sid image, kernel, initrd and debug binaries are in
`/workspace/inner`. GNOME Shell 51.0 and Niri 26.12 log in through GDM.
Commands below run in the outer VM. Allow about 40 seconds for GDM.

```sh
d=tests/desktops/inner.sh
"$d" start 2                 # or 3. For Niri use start 2 gl or start 3 gl
echo 'loginctl' | "$d" guest
"$d" key esc                 # leave GNOME Overview before changing resolution
sleep 2
"$d" layout                  # GNOME only. All outputs 1280x720 at scale 1
"$d" session                 # once per boot. Starts the GTK targets, peer and app
"$d" shot /workspace/inner/first.png 0
"$d" click 320 29            # centre of first screen in a two-screen row
sleep 2
"$d" click 320 124           # local pretend sign-in
sleep 2
"$d" click 320 29
```

Use `desktop niri` or `desktop gnome` **before** `session` to change the saved
GDM session, then wait for login again. Niri needs GL and a render node in
the outer VM. With GL, use `echo 'grim -o Virtual-2 /mnt/test/two.png' | "$d" user`
instead of QMP screenshots. Find it in `share/`. For three screens the first
centre is 213. Click coordinates span the entire desktop as 1280×720.
For a drag give logical start, end and total dimensions,
e.g. `"$d" drag 640 29 1920 29 2560 720`. Use `cable 2 off` and `cable 2 on`
to change the DRM connector. GNOME's `layout first` and `layout second` set
one screen to 125%. On Niri use `niri msg output Virtual-1 scale 1.25` and
`niri msg output Virtual-2 position set 1024 0` through `user`.

In GNOME allow remote interaction, select a monitor and share. Uncheck
Remember for fresh trials. In `user`, send one JSON line per live command to
`~/steps`. Check `~/events` for GTK coordinates, `~/peer` for frames and sound,
and `grep -A1 cursor_mode ~/calls` for metadata (4) or embedded pointer (2).
Count only the frontend SelectSources call, since the backend repeats it.
Restart the app process for each trial, because embedded mode sticks until exit.

For sleep, boot GNOME with `start 2 bochs` (one display) or Niri with GL.
After installing the app on a previous boot, run `serial` before `session`
to detach 9p, which loses its handles on S3. Hold a button via the peer,
then use `suspend`, `query-status` and `wake` if suspended. Inspect `boot.log`
for the pre-sleep button and media records. Some runs wake spontaneously.
Virtio scanouts can go black on resume even in grim. Finish with `"$d" stop`.
If the guest kernel panics after logging Power down, check that it synced
and unmounted the disk before ending that QEMU process.

## Build a new image

Use an empty `/workspace/inner`. Install debootstrap, qemu-system-x86,
qemu-system-gui, qemu-utils, e2fsprogs and Mesa in the outer VM. Build
`cargo build --locked -p othersky -p othersky-pretend` in the checkout
with `CARGO_PROFILE_DEV_DEBUG=0` (release refuses pretend). For Niri, stage
a trusted installation in `/workspace/inner/pkg/usr`, including its service
and session files. This run used Arch's Niri and matching libdisplay-info.so.4.
Run `"$d" build`. It bootstraps sid and makes a 7 GiB sparse qcow2 disk.
Keep the disk, kernel, initrd and share together. The optional `noble` prefix
selects a separately prepared Ubuntu image under `/workspace/inner/noble`.
