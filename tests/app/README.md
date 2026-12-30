# Whole app on Linux X11

Run `tests/app/run.sh` from the checkout. For a single case use
`tests/app/run.sh yes`, or pass several names. The default runs the cases in
`target/debug/othersky-pretend list` plus `mouse about settings entry change interrupt
used kill stop-connecting stop-listening stop-working stop-checking
stop-question profile`. Each failure leaves its screenshots in the printed
private directory. An assertion or a failed server report makes the run fail.

Build dependencies must already be in Cargo's cache. On Debian 12 install
Mesa 25 from bookworm-backports (lavapipe), Xvfb, xauth, xserver-xephyr,
x11-utils, x11-xserver-utils, xdotool, xfwm4, picom, dbus-x11, pulseaudio,
pulseaudio-utils, espeak-ng, python3-pil, python3-xlib and tesseract-ocr-eng
with tesseract-ocr, plus OpenSSL 3 or later for the pretend issuer. Three scenes run at once. Set `APP_JOBS` to adjust.
Set `APP_CACHE` to a private temporary directory to reuse shaders between
invocations. Allow extra time for a cold build and shader compilation.

Xephyr turns outer input into device events. The inner XTest keyboard
deliberately tries to answer a question too. The local server uses
`--desktop` for fixed window positions and pauses for screenshots. Each
test uses a fresh home. Only the pretend issuer and a loopback callback are
accepted by the test browser. No browser or desktop login is needed.

Run `tests/app/run.sh profile` alone for comparable numbers. The production
binary rejects the pretend service. This separate release build enables debug
assertions in account, engine, link and planner for their local test paths.
Set `PROFILE_TARGET` to choose a separate build directory. The measurement
covers only the app process, including its threads. CPU is the change in
user and system ticks from /proc/PID/stat over elapsed time, where 100%
is one core. RSS comes from /proc/PID/statm once a second for 60 seconds.
Working holds a titled task open. Software rendering, scheduling and other
work on a shared VM affect these numbers.
