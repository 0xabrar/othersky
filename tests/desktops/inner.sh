#!/bin/bash
# Disposable test VM only. See inner.md for the two images and their test accounts.
set -euo pipefail
driver=$(realpath "$0")
repo=$(cd "$(dirname "$0")/../.." && pwd)
build_image() {
    [[ ! -e root && ! -e inner.raw && ! -e inner.qcow2 ]] || exit 2
    mkdir -p share/assets
    cp "$repo"/tests/{app/xdg-open,desktops/window.py} "$repo"/{install.py,org.othersky.Othersky.desktop} share/
    cp "$repo/assets/othersky.png" share/assets/
    cp "${CARGO_TARGET_DIR:-$repo/target}"/debug/{othersky,othersky-pretend} share/
    sudo /usr/sbin/debootstrap --variant=minbase sid root https://deb.debian.org/debian
    printf '#!/bin/sh\nexit 101\n' | sudo tee root/usr/sbin/policy-rc.d >/dev/null
    sudo chmod +x root/usr/sbin/policy-rc.d
    sudo unshare -m bash -eu <<'INSIDE'
mount --make-rprivate /
mount -t proc proc root/proc
mount --rbind /dev root/dev
mount -t sysfs sys root/sys
chroot root env DEBIAN_FRONTEND=noninteractive bash -eu <<'PACKAGES'
apt-get update
apt-get install -y --no-install-recommends linux-image-amd64 systemd-sysv dbus-user-session \
    gdm3 gnome-session gnome-shell gnome-settings-daemon xwayland xdg-desktop-portal-gnome \
    pipewire-pulse wireplumber pulseaudio-utils libgl1-mesa-dri libegl1 libopus0 libvulkan1 \
    mesa-vulkan-drivers python3-dbus python3-gi python3-evdev gir1.2-gtk-4.0 python3-pil \
    gstreamer1.0-pipewire gstreamer1.0-plugins-good fonts-dejavu-core jq kmod libpam-systemd \
    libseat1 libinput10 libgbm1 libwayland-server0 libxkbcommon0 swaybg grim gnome-backgrounds dracut
apt-get clean
dracut --no-hostonly --add-drivers "ext4 virtio_blk virtio_pci virtio_gpu" -f /boot/inner.img "$(basename /usr/lib/modules/*)"
PACKAGES
INSIDE
    # A trusted Niri installation tree, including its GDM and systemd session files.
    if [[ -d pkg/usr ]]; then
        sudo cp -a --no-preserve=ownership pkg/usr/. root/usr/
        sudo chroot root ldconfig
        sudo chroot root niri --version
    fi
    sudo chroot root bash -eu <<'CHROOT'
rm -f /usr/sbin/policy-rc.d
echo inner >/etc/hostname
echo '127.0.0.1 localhost inner' >/etc/hosts
echo '/dev/vda / ext4 defaults 0 1' >/etc/fstab
mkdir -p /var/empty
for name in tester guest; do
    useradd -m -k /var/empty -s /bin/bash -G input "$name"
    passwd -d "$name"
    mkdir -p /home/$name/.config
    echo 99 >/home/$name/.config/gnome-initial-setup-done
    chown -R "$name:$name" /home/$name/.config
done
printf '[daemon]\nAutomaticLoginEnable=true\nAutomaticLogin=tester\n' >/etc/gdm3/daemon.conf
systemctl enable gdm3
mkdir -p /usr/lib/systemd/system-sleep
mkdir -p /mnt/test
cat >/usr/local/bin/runner <<'RUNNER'
#!/bin/bash
set -e
mount -t 9p -o trans=virtio,version=9p2000.L,msize=512000 test /mnt/test
cd /mnt/test
while :; do
    if [[ -e request ]]; then
        mv request running
        result=0
        bash -eu running </dev/null >output 2>&1 || result=$?
        rm running
        echo "$result" >status
        mv status done
    fi
    sleep .15
done
RUNNER
chmod +x /usr/local/bin/runner
cat >/etc/systemd/system/inner.service <<'UNIT'
[Unit]
After=local-fs.target
[Service]
ExecStart=/usr/local/bin/runner
Restart=on-failure
TimeoutStopSec=3
[Install]
WantedBy=multi-user.target
UNIT
systemctl enable inner.service
cat >/usr/lib/systemd/system-sleep/evidence <<'HOOK'
#!/bin/bash
{
echo "SLEEP $1 $(date +%s%3N)"
grep 'event.*button' /home/tester/events|tail -2
grep -E '"event":"(frame|end|sound)"' /home/tester/peer|tail -2
} |tee -a /var/tmp/evidence >/dev/ttyS0
HOOK
chmod +x /usr/lib/systemd/system-sleep/evidence

CHROOT
    sudo cat root/boot/vmlinuz-* >kernel
    sudo cat root/boot/inner.img >initrd
    truncate -s 7G inner.raw
    sudo /usr/sbin/mkfs.ext4 -q -F -d root inner.raw
    qemu-img convert -f raw -O qcow2 inner.raw inner.qcow2
    unlink inner.raw
}
mkdir -p /workspace/inner
cd /workspace/inner
if [[ ${1-} == build ]]; then build_image; exit; fi
image=()
if [[ ${1-} == noble ]]; then cd noble; image=(noble); shift; fi
[[ -e inner.qcow2 && -e kernel && -e initrd && -d share ]] || exit 2

guest() {
    [[ -f pid ]] || { echo "The guest is off" >&2; exit 1; }
    if [[ -e serial-mode ]]; then
        python3 -c '
import sys,socket,base64
s=socket.socket(socket.AF_UNIX)
s.settimeout(32)
s.connect("control")
s.sendall(base64.b64encode(sys.stdin.buffer.read())+b"\n")
r,b=s.makefile("rb").readline().split(b" ",1)
sys.stdout.buffer.write(base64.b64decode(b))
sys.exit(int(r))'
        return
    fi
    [[ ! -e share/running && ! -e share/request ]] || exit 2
    rm -f share/done
    cat >share/tmp
    mv share/tmp share/request
    for i in {1..600}; do
        if [[ -f share/done ]]; then
            cat share/output
            return "$(cat share/done)"
        fi
        sleep .1
    done
    echo 'Guest timed out' >&2;exit 1
}
qmp() {
python3 - "$@" <<'PY'
import json, os, socket, sys, time
s=socket.socket(socket.AF_UNIX)
s.connect("qmp")
f=s.makefile()
f.readline()
def cmd(name,**args):
    s.sendall((json.dumps(dict(execute=name,arguments=args))+"\n").encode())
    while True:
        reply=json.loads(f.readline())
        if "error" in reply: raise RuntimeError(reply)
        if "return" in reply: return reply["return"]
cmd("qmp_capabilities")
what,*a=sys.argv[1:]
if what=="shot":
    cmd("screendump",filename=os.path.abspath(a[0]),device="gpu",head=int(a[1]) if len(a)>1 else 0,format="png")
elif what=="drag":
    x,y,x2,y2,w,h=map(int,a)
    def go(x,y):
        cmd("input-send-event",events=[dict(type="abs",data=dict(axis=k,value=round(v*32767/d))) for k,v,d in [('x',x,w),('y',y,h)]])
    def button(down):
        cmd("input-send-event",events=[dict(type="btn",data=dict(button="left",down=down))])
    go(x,y)
    time.sleep(.4)
    button(True)
    time.sleep(.2)
    for i in range(1,37):
        go(x+(x2-x)*i/36,y+(y2-y)*i/36)
        time.sleep(.04)
    button(False)
elif what=="click":
    x,y=map(int,a)
    def send(*events):cmd("input-send-event",events=events)
    send(*[dict(type="abs",data=dict(axis=k,value=round(v*32767/d))) for k,v,d in [('x',x,1279),('y',y,719)]])
    time.sleep(1)
    for down in [True,False]:
        send(dict(type="btn",data=dict(button="left",down=down)))
        time.sleep(.1)
elif what=="key":cmd("send-key",keys=[dict(type="qcode",data=k) for k in a])
else: print(cmd(what))
PY
}
cmd=$1
shift
case "$cmd" in
    start)
        [[ ! -e pid && ! -e share/request && ! -e share/running ]] || exit 1
        rm -f serial-mode
        outputs=${1:-2}
        [[ $outputs == 2 || $outputs == 3 ]] || exit 2
        video="video=Virtual-1:1280x720e video=Virtual-2:1280x720e"
        if [[ $outputs == 3 ]]; then video+=" video=Virtual-3:1280x720e"; fi
        run=(qemu-system-x86_64)
        display=none
        device=virtio-gpu-pci,id=gpu,max_outputs=$outputs,xres=1280,yres=720
        if [[ ${2:-} == gl ]]; then
            run=(sudo -u "$(id -un)" -g render qemu-system-x86_64)
            display=egl-headless,rendernode=/dev/dri/renderD128
            device=${device/virtio-gpu-pci/virtio-gpu-gl-pci}
        elif [[ ${2:-} == bochs ]]; then
            device=bochs-display,id=gpu
            video="video=Virtual-1:1280x720e"
        fi
        "${run[@]}" -enable-kvm -machine q35 -cpu host -smp 3 -m 4096 -nic none \
            -drive file=inner.qcow2,format=qcow2,if=virtio -kernel kernel -initrd initrd \
            -append "root=/dev/vda rw console=ttyS0 $video" -display "$display" -vga none \
            -device "$device" \
            -device qemu-xhci -device usb-tablet \
            -virtfs local,path=share,mount_tag=test,security_model=none \
            -qmp unix:qmp,server=on,wait=off -serial file:boot.log \
            -serial unix:control,server=on,wait=off -daemonize -pidfile pid
        ;;
    guest) guest ;;
    serial)
        guest <<'SERIAL'
cp -f othersky-pretend xdg-open window.py /opt/
test -x /home/tester/.local/bin/othersky || { echo 'Install the test build before switching to serial' >&2; exit 1; }
cat >/usr/local/bin/serial-test <<'EOF'
#!/usr/bin/python3
import tty,subprocess,base64
with open('/dev/ttyS1','r+b',buffering=0) as port:
    tty.setraw(port.fileno())
    while line:=port.readline():
        r=subprocess.run(['bash','-eu'],input=base64.b64decode(line),stdout=subprocess.PIPE,stderr=subprocess.STDOUT,cwd='/opt')
        port.write(str(r.returncode).encode()+b' '+base64.b64encode(r.stdout)+b'\n')
EOF
chmod +x /usr/local/bin/serial-test
systemd-run --unit=serial-test /usr/local/bin/serial-test
SERIAL
        touch serial-mode
        sleep 1
        echo 'systemctl stop inner; umount /mnt/test' | guest
        ;;
    desktop)
        [[ $1 == gnome || $1 == niri ]] || exit 2
        guest <<EOF
test -f /usr/share/wayland-sessions/$1.desktop
busctl call org.freedesktop.Accounts /org/freedesktop/Accounts/User1000 org.freedesktop.Accounts.User SetSession s "$1"
busctl call org.freedesktop.Accounts /org/freedesktop/Accounts/User1000 org.freedesktop.Accounts.User SetSessionType s wayland
systemctl restart gdm --no-block
EOF
        ;;
    layout)
        [[ ${1:-all} =~ ^(all|first|second)$ ]] || exit 2
        "$driver" "${image[@]}" user <<EOF
python3 - "${1:-all}" <<'PY'
import dbus, sys
bus = dbus.SessionBus()
name = "org.gnome.Mutter.DisplayConfig"
display = dbus.Interface(bus.get_object(name, "/org/gnome/Mutter/DisplayConfig"), name)
serial, outputs, _, _ = display.GetCurrentState()
monitors = []
x = 0
for index, (spec, modes, props) in enumerate(sorted(outputs, key=lambda row: row[0][0])):
    mode = next(m for m in modes if m[1:3] == (1280, 720))
    scale = 1.25 if sys.argv[1] == {0: "first", 1: "second"}.get(index) else 1.
    if scale not in mode[5]:
        raise SystemExit(f"{spec[0]} does not offer scale {scale}")
    monitors.append((x, 0, scale, 0, index == 0, [(spec[0], mode[0], dbus.Dictionary(signature='sv'))]))
    x += round(1280 / scale)
display.ApplyMonitorsConfig(serial, 1, monitors, dbus.Dictionary(signature='sv'))
PY
EOF
        ;;
    session)
        "$driver" "${image[@]}" user <<'RUN'
test -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY"
if [[ $XDG_CURRENT_DESKTOP == GNOME ]]; then
    gsettings set org.gnome.desktop.session idle-delay 0
fi
pactl load-module module-null-sink sink_name=silent
pactl load-module module-null-sink sink_name=speakers
pactl load-module module-remap-source master=silent.monitor source_name=mic
sleep 1
pactl set-default-source mic
pactl set-default-sink speakers
if [[ -f install.py ]]; then
    python3 install.py ./othersky
    rm -f ~/.config/autostart/org.othersky.Othersky.desktop
fi
test -x "$app"
rm -f ~/approved
nohup python3 window.py org.othersky.Probe >~/events 2>~/probe.log </dev/null &
test -p ~/steps || mkfifo ~/steps
exec 3<>~/steps
nohup ./othersky-pretend live --wayland <&3 >~/peer 2>~/peer.err &
for i in {1..80}; do grep -q '^OTHERSKY_PRETEND=http://127.0.0.1:' ~/peer && break; sleep .1; done
read -r url <~/peer
[[ $url == OTHERSKY_PRETEND=http://127.0.0.1:* ]]
export "$url"
nohup dbus-monitor --session "type='method_call',member='SelectSources'" >~/calls 2>&1 </dev/null &
nohup "$app" --log --login >~/app.log 2>&1 </dev/null &
echo $! >~/app.pid
sleep 3
kill -0 "$(cat ~/app.pid)"
RUN
        ;;
    user)
        {
            cat <<'BEGIN'
runuser -u tester -- env XDG_RUNTIME_DIR=/run/user/1000 DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus bash -eu <<'TEST'
if mountpoint -q /mnt/test; then cd /mnt/test; else cd /opt; fi
while IFS= read -r pair; do
    case "$pair" in WAYLAND_DISPLAY=*|XDG_CURRENT_DESKTOP=*|XDG_SESSION_TYPE=*|DISPLAY=*|XAUTHORITY=*|NIRI_SOCKET=*) export "$pair";; esac
done < <(systemctl --user show-environment)
export PATH=$PWD:$PATH GDK_BACKEND=wayland PULSE_SOURCE=mic PULSE_SINK=speakers
export XDG_SESSION_ID=$(loginctl show-user tester -p Display --value)
if [[ -s ~/peer ]]; then
    read -r url <~/peer
    [[ $url == OTHERSKY_PRETEND=http://127.0.0.1:* ]]
    export "$url"
fi
app=$HOME/.local/bin/othersky
BEGIN
            cat
            printf '\nTEST\n'
        } | guest ;;
    cable)
        [[ $1 =~ ^[123]$ && ( $2 == on || $2 == off ) ]] || exit 2
        guest <<EOF
echo "$2" >/sys/class/drm/card0-Virtual-$1/status
udevadm trigger --action=change /sys/class/drm/card0
EOF
        ;;
    stop)
        echo 'systemd-run --on-active=1 systemctl poweroff' | guest
        for i in {1..120}; do [[ -e pid ]] || exit 0; sleep 1; done
        exit 1 ;;
    suspend) echo 'systemctl suspend' | guest ;;
    wake) qmp system_wakeup ;;
    click|drag|key|shot|query-status) qmp "$cmd" "$@" ;;
    *) echo 'See tests/desktops/inner.md' >&2; exit 2 ;;
esac
