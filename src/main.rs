mod answers;
mod answers_windows;
mod app;
mod clip;
mod controller;
mod curtain;
mod engine;
mod guard;
mod icons;
mod keycaps;
mod keys;
mod limits;
mod motion;
mod notice;
mod outputs;
mod panel;
mod pictures;
mod place;
mod pointer;
mod question;
mod settings;
mod sky;
mod state;
mod windows;
use anyhow::{Result, ensure};
use keys::Keys;
use othersky_core::Desktop;
use othersky_desktops::{Drag, Field, Keyboard, Quirks, Sees, Windows};
use othersky_shortcuts::Held;
use rune::{
    App, AppSpec, Color, El, KeyPolicy, OverlayInput, OverlayOptions, OverlaySpec, TextStyle, el,
    text,
};
use std::io::{Read, Write};

use settings::Settings;
use std::{
    env, fs,
    os::unix::net::{UnixListener, UnixStream},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
type Bus = mpsc::Sender<Msg>;
/// Where in its window a click landed. None for a key.
type At = Option<[f32; 2]>;
fn clicked(tx: &rune::Tx) -> At {
    tx.press_point().map(|p| [p.window_x, p.window_y])
}
enum Msg {
    Event(othersky_core::Event),
    Escape(u32),
    Shown(String, [f32; 4]),
    ChoiceKey(bool),
    Click(bool),
    Confirm(String, std::time::Instant),
    /// The question has faded out.
    Gone,
    Arrived(u64),
    Mouse(bool),
    Account,
    Refresh,
    Problem(String, usize),
    OpenConfig(std::path::PathBuf, At),
    Help(usize),
    NoticeHover(bool),
    Blur,
    Grab([f32; 2]),
    Drag(bool, [f32; 2]),
    /// The pointer lies still, and something under it has changed.
    Nudge,
    Toggle,
    ToggleMute,
    /// One of the two shortcuts was used. `person` is false when a program pressed the keys, and
    /// only the person may unmute.
    Used {
        which: usize,
        person: bool,
    },
    /// The desktop's answer about these keys.
    Shortcuts(keys::Pair, [keys::State; 2]),
    /// Whether the desktop needs a line to open othersky at login.
    Login(keys::State),
    /// The person clicked Add: the shortcuts, or what opens at login.
    Add(At),
    AddLogin(At),
    /// A key while the person chooses a new shortcut.
    Pressed(String, u16, bool),
    Focus,
    Panel,
    /// Othersky was started while it was already running.
    Again,
    /// Have the desktop ask again which screen to share.
    OtherScreen,
    /// A screen was plugged in, unplugged or changed.
    Screens,
    Power(At),
    Away(othersky_away::Away),
    Mute,
    Type,
    Close,
    Say(String),
    Record(bool),
    Cancel,
    Save(Box<Settings>),
    /// The person has finished typing the phrases that start and stop it.
    Phrased,
    Quit(At),
    /// The settings have sent everything they still had to save.
    Settled,
}
fn c(hex: u32) -> Color {
    let channel = |shift: u32| rune::color::srgb_decode(((hex >> shift) & 255) as f32 / 255.);
    Color {
        r: channel(16),
        g: channel(8),
        b: channel(0),
        a: 1.,
    }
}
fn label(s: impl rune::IntoTextStr, size: f32, weight: f32, color: Color) -> El {
    text(s).font(TextStyle::new(size, weight)).color(color)
}
#[derive(Clone, Copy)]
struct DesktopPixels([f32; 4]);

struct RunePoints([f32; 4]);

#[derive(Clone, Copy, PartialEq)]
struct Primary {
    origin: [f32; 2],
    scale: f32,
    /// How many desktop pixels one point of our windows covers.
    unit: f32,
}

// Rune knows the scale actually chosen from XSettings, Xft or physical dimensions.
// Only the UI thread can query it. Placement also runs on the controller thread.
static PRIMARY: std::sync::RwLock<Primary> = std::sync::RwLock::new(Primary {
    origin: [0.; 2],
    scale: 1.,
    unit: 1.,
});

impl Primary {
    fn current() -> Self {
        *PRIMARY.read().expect("display lock")
    }

    fn points(self, DesktopPixels([x, y, w, h]): DesktopPixels) -> RunePoints {
        RunePoints([x - self.origin[0], y - self.origin[1], w, h].map(|v| v / self.scale))
    }
}

// Layout, hit testing and on_layout count in the desktop's points, whatever Rune's own scale is.
fn pixels<T: 'static>(s: &T, cx: &mut rune::Cx<T>, view: fn(&T, &mut rune::Cx<T>) -> El) -> El {
    cx.zoom(outputs::unit() / Primary::current().scale);
    view(s, cx)
}
fn command(byte: u8) -> Option<Msg> {
    match byte {
        b't' => Some(Msg::Toggle),
        b'm' => Some(Msg::ToggleMute),
        b'a' => Some(Msg::Again),
        _ => None,
    }
}
/// Whether this is the command of a shortcut that is still held from the last time.
fn still_held(held: &mut Held, byte: u8, now: Instant) -> bool {
    match byte {
        b't' => !held.press(0, now),
        b'm' => !held.press(1, now),
        _ => false,
    }
}
#[test]
fn a_held_shortcut_is_one_command() {
    let start = Instant::now();
    let mut held = Held::default();
    let mut passes = |byte, ms| !still_held(&mut held, byte, start + Duration::from_millis(ms));
    assert!(passes(b't', 0));
    // The first repeat takes its time, and then they come quickly for as long as it lasts.
    for ms in (500..5000).step_by(33) {
        assert!(!passes(b't', ms), "{ms}");
    }
    // The other shortcut, and opening othersky again, have nothing to do with it.
    assert!(passes(b'm', 5000));
    assert!(passes(b'a', 5000) && passes(b'a', 5001));
    assert!(passes(b't', 6100));
}
#[test]
fn instance_commands() {
    assert!(matches!(command(b't'), Some(Msg::Toggle)));
    assert!(matches!(command(b'm'), Some(Msg::ToggleMute)));
    assert!(matches!(command(b'a'), Some(Msg::Again)));
    assert!(command(0).is_none());
}

fn main() {
    if let Err(why) = start() {
        eprintln!("Error: {why:?}");
        // Whoever opened it from their apps would only see that nothing happens.
        controller::desktop_message(&format!("Othersky couldn’t start. {why}"));
        std::process::exit(1)
    }
}
fn start() -> Result<()> {
    othersky_core::exe();
    let desktop = Desktop::current();
    let quirks = Quirks::of(desktop);
    if !desktop.wayland() && guard::waited()? {
        return Ok(());
    }
    let has = |f: &str| env::args().any(|arg| arg == f);
    ensure!(
        desktop.wayland() || env::var_os("DISPLAY").is_some(),
        "No display"
    );
    // Rune's pointer-only XWayland fallback rejects a panel that takes keys.
    // Use its full X11 host on Mutter, keeping Wayland for capture and input.
    let xwayland = quirks.windows == Windows::Xwayland;
    if xwayland {
        ensure!(
            env::var_os("DISPLAY").is_some() && x11rb::connect(None).is_ok(),
            "Othersky needs XWayland on GNOME. Enable it and try again."
        );
    }
    if xwayland && env::var("RUNE_UNIX_BACKEND").as_deref() != Ok("x11") {
        use std::os::unix::process::CommandExt;
        return Err(std::process::Command::new(env::current_exe()?)
            .args(env::args_os().skip(1))
            .env("RUNE_UNIX_BACKEND", "x11")
            .exec()
            .into());
    }
    let action = if has("--toggle") {
        b't'
    } else if has("--mute") {
        b'm'
    } else {
        b'a'
    };
    let demo = cfg!(test) || has("--demo");
    let dir = Settings::config()?;
    let lock_path = dir.join("instance.lock");
    let previous_install = lock_path.exists();
    let lock = fs::File::create(lock_path)?;
    let socket = dir.join("instance.sock");
    if lock.try_lock().is_err() {
        if !has("--login") {
            UnixStream::connect(socket)?.write_all(&[action])?;
        }
        return Ok(());
    }
    if socket.exists() {
        fs::remove_file(&socket)?
    }
    let listener = UnixListener::bind(socket)?;
    // Without it everything works, except that a crash could leave a key down until the next start.
    let _guard = if cfg!(test) || desktop.wayland() {
        None
    } else {
        guard::Guard::start().ok()
    };
    let prefs = Settings::load(&dir, previous_install);
    let (bus, rx) = mpsc::channel();
    let keys = Keys::new(bus.clone(), &prefs, quirks)?;
    if action == b't' {
        bus.send(Msg::Toggle)?
    } else if !has("--login") && !prefs.show_when_off {
        bus.send(Msg::Panel)?
    }
    let privacy = limits::Privacy::default();
    let engine = if demo {
        engine::Engine::demo(prefs.options(quirks.picker, &[]), bus.clone())
    } else {
        engine::Engine::start(
            Settings::state()?,
            prefs.options(quirks.picker, &[]),
            privacy.clone(),
            bus.clone(),
        )?
    };
    let system = bus.clone();
    othersky_away::watch(quirks, move |a| {
        let _ = system.send(Msg::Away(a));
    });
    let server = bus.clone();
    thread::spawn(move || {
        let mut held = Held::default();
        if action == b't' {
            // The shortcut that started othersky may still be down.
            held.press(0, Instant::now());
        }
        for mut stream in listener.incoming().flatten() {
            let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
            let mut byte = [b'a'];
            if stream.read(&mut byte).is_ok()
                && let Some(msg) = command(byte[0])
                && !(quirks.repeats_commands && still_held(&mut held, byte[0], Instant::now()))
                && server.send(msg).is_err()
            {
                return;
            }
        }
    });
    // The launcher's name, so the desktop knows whose windows these are.
    rune::set_app_id(othersky_core::APP_ID);
    // Rune never animates the first frame of a window. Warmed up at the start, a window has had
    // its first frame before anything arrives in it.
    let options = |input| OverlayOptions {
        input,
        prewarm: true,
        xwayland_input: true,
        ..Default::default()
    };
    let mut app = App::new(AppSpec {
        fonts: &[
            include_bytes!("../assets/Geist.ttf"),
            include_bytes!("../assets/Inter-Medium.otf"),
        ],
        families: ("Geist", "monospace"),
        ..AppSpec::new("Othersky", (420., 550.), || (), |_, _| el())
    })
    .font_smoothing(rune::FontSmoothing::WindfoilChromium)
    .windowless();
    let mut initial = sky::Sky::new(bus.clone(), quirks);
    let mut settings = panel::Panel::new(bus.clone(), prefs.clone(), demo, privacy.clone(), quirks);
    // X11 has answered already.
    settings.shortcuts = keys.shortcuts.shown.clone();
    let input = panel::Entry::new(bus.clone());
    if quirks.field.in_sky() {
        initial.input = Some(input);
    } else {
        settings.input = Some(input);
    }
    let drag_image =
        (quirks.drag == Drag::Picture).then(|| sky::drag_image(&mut app, initial.shader.clone()));
    initial.drag_image = drag_image.clone();
    let sky = app.overlay(
        OverlaySpec::new("Othersky sky", (sky::WIDTH, sky::HEIGHT), |s, cx| {
            pixels(s, cx, sky::view)
        })
        .on_displays(|s, _, displays, _| {
            outputs::update(displays, s.quirks.windows);
            let _ = s.bus.send(Msg::Screens);
        })
        .poll(sky::poll)
        .prewarm_shaders([initial.shader.clone()])
        .options(OverlayOptions {
            keys: match quirks.field {
                // Exclusive starts with no keyboard at all, and only takes it when asked to.
                Field::InSky(Keyboard::WhileTyping) => KeyPolicy::Exclusive,
                Field::InSky(Keyboard::TakenByClicks) => KeyPolicy::OnDemand,
                Field::InSettings(_) => KeyPolicy::None,
            },
            ..options(OverlayInput::Regions)
        })
        .on_focus(|s, focused, tx| {
            s.focused = focused;
            if s.typing && s.input.is_some() {
                if focused {
                    tx.focus("entry", false)
                }
                let _ = s.bus.send(if focused { Msg::Focus } else { Msg::Blur });
            }
        })
        .exclusive_zone(rune::ExclusiveZone::Ignore),
        initial,
    );
    let panel = app.overlay(
        OverlaySpec::new("Othersky settings", (480., 630.), |s: &panel::Panel, cx| {
            // Rune's X11 region watcher reports window points even when the
            // view is zoomed. Scale the card so both pointer paths hit the same tile.
            cx.zoom(outputs::unit() / Primary::current().scale);
            panel::view(s, cx).origin(0., 0.).scale(s.fit)
        })
        .options(OverlayOptions {
            keys: KeyPolicy::OnDemand,
            ..options(OverlayInput::Regions)
        })
        .animate_reveal()
        .exclusive_zone(rune::ExclusiveZone::Ignore)
        .on_focus(|s, focused, _| {
            // Layer-shell compositors can move focus just because the pointer
            // left the card. They give us no way to tell that from a click.
            if s.input.is_some() && s.quirks.sees == Sees::OurWindows {
                let _ = s.bus.send(if focused { Msg::Focus } else { Msg::Blur });
            }
            if !focused {
                s.stop_listening()
            }
        })
        .modifier_keys()
        .on_key(panel::Panel::press)
        .poll(panel::poll),
        settings,
    );
    let notice = app.overlay(
        OverlaySpec::new("Othersky notice", (1., 1.), |s, cx| {
            pixels(s, cx, notice::view)
        })
        .animate_reveal()
        .options(options(OverlayInput::Regions))
        .exclusive_zone(rune::ExclusiveZone::Ignore),
        notice::Notice::new(bus.clone()),
    );
    let note = app.overlay(
        OverlaySpec::new("Othersky reply", (1., 1.), |s, cx| {
            pixels(s, cx, question::view)
        })
        .animate_reveal()
        .poll(question::poll)
        .options(options(OverlayInput::Regions))
        .exclusive_zone(rune::ExclusiveZone::Ignore),
        question::Prompt::new(bus.clone()),
    );
    let layout = if quirks.windows != Windows::Pixels {
        answers::desktop(1, 1)
    } else {
        let ([w, h], _) = outputs::screens(keys.x11())?;
        answers::desktop(w as u32, h as u32)
    };
    #[cfg(test)]
    limits::tests::start(bus.clone(), privacy.clone(), app.handle());
    let ink = answers_windows::Ink::new(
        &mut app,
        answers::Sheet::new(bus, layout, prefs.reply_size),
        quirks,
    );
    let pointer = quirks.own_pointer.then(|| pointer::Pointer::new(&mut app));
    let ui = windows::Ui {
        quirks,
        privacy,
        app: app.handle(),
        sky,
        drag_image,
        panel,
        notice,
        note,
        ink,
        pointer,
    };
    let app_handle = app.handle();
    ui.sky.clone().update(move |_, _| {
        outputs::update(&rune::displays(), quirks.windows);
        thread::spawn(move || {
            if let Err(e) = controller::run(ui, rx, keys, prefs, engine, dir) {
                eprintln!("Othersky stopped: {e}");
                app_handle.quit()
            }
        });
    });
    app.run();
    drop(lock);
    Ok(())
}
