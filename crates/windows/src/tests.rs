use super::*;
use serde_json::json;
use std::{
    io::{Read, Write},
    os::unix::net::{UnixListener, UnixStream},
    thread,
    time::{Duration, Instant},
};

fn socket(
    desktop: Desktop,
    server: impl FnOnce(UnixListener) + Send + 'static,
) -> (Box<dyn Windows>, thread::JoinHandle<()>) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("socket");
    let listener = UnixListener::bind(&path).unwrap();
    let handle = thread::spawn(move || {
        server(listener);
        drop(dir);
    });
    (provider(desktop, path), handle)
}

fn expect(s: &mut UnixStream, request: &[u8]) {
    let mut got = vec![0; request.len()];
    s.read_exact(&mut got).unwrap();
    assert_eq!(got, request);
}

fn tree(body: &[u8]) -> Vec<u8> {
    [
        b"i3-ipc".as_slice(),
        &(body.len() as u32).to_ne_bytes(),
        &4u32.to_ne_bytes(),
        body,
    ]
    .concat()
}

#[test]
fn sway_floats_above_tiles_and_reuses_the_connection() {
    let (mut windows, server) = socket(Desktop::Sway, |listener| {
        let mut s = listener.accept().unwrap().0;
        let tile = json!({"type":"con","app_id":"foot","focused":true,"visible":true,
            "rect":{"x":-60,"y":0,"width":100,"height":80},"nodes":[],"floating_nodes":[]});
        let float = json!({"type":"floating_con","app_id":null,"window_properties":{"class":"Editor"},
            "focused":false,"visible":true,"rect":{"x":-20,"y":10,"width":20,"height":30},
            "nodes":[],"floating_nodes":[]});
        let mut hidden = float.clone();
        hidden["visible"] = false.into();
        hidden["app_id"] = "ignored".into();
        let reply = json!({"type":"root","nodes":[
            {"type":"output","nodes":[{"type":"workspace","nodes":[],"floating_nodes":[float,hidden]}],"floating_nodes":[]},
            {"type":"output","nodes":[{"type":"workspace","nodes":[tile],"floating_nodes":[]}],"floating_nodes":[]}
        ],"floating_nodes":[]});
        for _ in 0..4 {
            expect(&mut s, &tree(&[]));
            let frame = tree(reply.to_string().as_bytes());
            s.write_all(&frame[..8]).unwrap();
            s.write_all(&frame[8..]).unwrap();
        }
    });
    assert_eq!(windows.focused(), Target::App("foot".into()));
    assert_eq!(windows.at([-20, 10]), Target::App("Editor".into()));
    assert_eq!(windows.at([0, 10]), Target::App("foot".into()));
    assert_eq!(windows.at([40, 10]), Target::Nothing);
    server.join().unwrap();
    assert_eq!(windows.at([0, 10]), Target::Unknown);
}

#[test]
fn hyprland_uses_visible_workspaces_and_floating_focus_order() {
    let (mut windows, server) = socket(Desktop::Hyprland, |listener| {
        let query = |cmd: &str, v: Value| {
            let mut s = listener.accept().unwrap().0;
            expect(&mut s, cmd.as_bytes());
            s.write_all(v.to_string().as_bytes()).unwrap();
        };
        query(
            "j/activewindow",
            json!({"class":"", "initialClass":"kitty"}),
        );
        query(
            "j/monitors",
            json!([{"id":1,"activeWorkspace":{"id":2},"specialWorkspace":{"id":0}}]),
        );
        let window = |class, workspace, floating, history| {
            json!({"class":class,"mapped":true,"hidden":false,
            "monitor":1,"workspace":{"id":workspace},"at":[-40,10],"size":[100,80],"floating":floating,
            "focusHistoryID":history,"fullscreen":0,"pinned":false})
        };
        query(
            "j/clients",
            json!([
                window("front", 2, true, 1),
                window("behind", 2, true, 3),
                window("tile", 2, false, 0),
                window("elsewhere", 1, true, 0)
            ]),
        );
    });
    assert_eq!(windows.focused(), Target::App("kitty".into()));
    assert_eq!(windows.at([-10, 20]), Target::App("front".into()));
    server.join().unwrap();
    assert_eq!(windows.focused(), Target::Unknown);
}

fn niri(s: &mut UnixStream, command: &str, result: Value) {
    expect(s, format!("\"{command}\"\n").as_bytes());
    writeln!(s, "{}", json!({"Ok":{(command):result}})).unwrap();
}

#[test]
fn niri_only_needs_windows_for_a_tiled_desktop() {
    let (mut windows, server) = socket(Desktop::Niri, |listener| {
        let mut s = listener.accept().unwrap().0;
        niri(
            &mut s,
            "Windows",
            json!([{"is_floating":false,"app_id":"foot"}]),
        );
        niri(&mut s, "FocusedWindow", json!({"app_id":"foot"}));
    });
    assert_eq!(windows.at([10, 20]), Target::Unknown);
    assert_eq!(windows.focused(), Target::App("foot".into()));
    server.join().unwrap();
}

#[test]
fn niri_finds_floating_windows_and_leaves_tiled_ones_unknown() {
    let (mut windows, server) = socket(Desktop::Niri, |listener| {
        let mut s = listener.accept().unwrap().0;
        niri(&mut s, "FocusedWindow", json!({"app_id":"org.kde.konsole"}));
        for _ in 0..3 {
            let window = |id: u8, space: u8, app: &str, floating: bool, at: Value| {
                json!({"id":id,"workspace_id":space,"app_id":app,"is_floating":floating,
                "layout":{"tile_pos_in_workspace_view":at,"tile_size":[100,100]}})
            };
            niri(
                &mut s,
                "Windows",
                json!([
                    window(5, 3, "foot", true, json!([10.5, 20])),
                    window(6, 3, "behind", true, json!([50, 20])),
                    window(7, 3, "tiled", false, Value::Null),
                    window(8, 4, "elsewhere", true, json!([10, 20])),
                ]),
            );
            niri(
                &mut s,
                "Outputs",
                json!({"off":{"logical":null},
                "DP-1":{"logical":{"x":-400,"y":100,"width":400,"height":300}}}),
            );
            niri(
                &mut s,
                "Workspaces",
                json!([{"id":3,"is_active":true,"output":"DP-1","active_window_id":5}]),
            );
        }
    });
    assert!(!windows.full());
    assert_eq!(windows.focused(), Target::App("org.kde.konsole".into()));
    assert_eq!(windows.at([-380, 130]), Target::App("foot".into()));
    assert_eq!(windows.at([-340, 130]), Target::App("foot".into()));
    assert_eq!(windows.at([-100, 350]), Target::Unknown);
    server.join().unwrap();
    assert_eq!(windows.at([-380, 130]), Target::Unknown);
}

#[test]
fn broken_half_or_stalled_replies_never_mean_background() {
    for desktop in [Desktop::Sway, Desktop::Hyprland, Desktop::Niri] {
        for fault in ["nonsense", "half", "slow"] {
            let (mut windows, server) = socket(desktop, move |listener| {
                let mut s = listener.accept().unwrap().0;
                let (request, mut reply) = match desktop {
                    Desktop::Sway => (tree(&[]), tree(b"not json")),
                    Desktop::Hyprland => (b"j/activewindow".to_vec(), b"{bad}".to_vec()),
                    _ => (b"\"FocusedWindow\"\n".to_vec(), b"{bad}\n".to_vec()),
                };
                expect(&mut s, &request);
                if fault != "nonsense" {
                    reply.truncate(reply.len() / 2);
                }
                s.write_all(&reply).unwrap();
                if fault == "slow" {
                    thread::sleep(Duration::from_millis(250));
                }
            });
            let start = Instant::now();
            assert_eq!(windows.focused(), Target::Unknown);
            assert!(start.elapsed() < Duration::from_millis(200));
            server.join().unwrap();
            assert_eq!(windows.focused(), Target::Unknown);
        }
    }
}

#[test]
fn kwin_session() {
    // Run the peer and the provider together, on a private bus.
    let dir = tempfile::tempdir().unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    let status = std::process::Command::new("dbus-run-session")
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", dir.path())
        .env("XDG_RUNTIME_DIR", dir.path())
        .env("OTHERSKY_TEST_BUS", "1")
        .arg("--")
        .arg(std::env::current_exe().unwrap())
        .args(["--ignored", "--exact", "tests::fake_kwin"])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
#[ignore = "run by kwin_session on its private D-Bus"]
fn fake_kwin() {
    use futures_util::StreamExt;
    use zbus::{Connection, MessageStream};
    assert_eq!(env::var("OTHERSKY_TEST_BUS").unwrap(), "1");
    let (ready, start) = std::sync::mpsc::channel();
    let peer = thread::spawn(move || {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let bus = Connection::session().await.unwrap();
                bus.request_name("org.kde.KWin").await.unwrap();
                let mut stream = MessageStream::from(&bus);
                let mut unloaded = false;
                ready.send(()).unwrap();
                while let Some(Ok(call)) = stream.next().await {
                    let header = call.header();
                    if header.message_type() != zbus::message::Type::MethodCall {
                        continue;
                    }
                    match header.member().unwrap().as_str() {
                        "loadScript" => {
                            let (path, plugin): (String, String) =
                                call.body().deserialize().unwrap();
                            assert!(unloaded);
                            assert_eq!(plugin, "org.othersky.Windows");
                            assert!(
                                std::fs::read_to_string(path)
                                    .unwrap()
                                    .contains("workspace.windowAt")
                            );
                            bus.reply(&header, &7i32).await.unwrap();
                        }
                        "run" => {
                            assert_eq!(header.path().unwrap().as_str(), "/Scripting/Script7");
                            bus.reply(&header, &()).await.unwrap();
                            for (answer, request) in [
                                ("ready", "null"),
                                ("app:konsole", "[-10,5]"),
                                ("app:editor", ""),
                            ] {
                                let response = bus
                                    .call_method(
                                        Some(header.sender().unwrap().as_str()),
                                        "/Othersky",
                                        Some("org.othersky.Windows"),
                                        "Next",
                                        &answer,
                                    )
                                    .await
                                    .unwrap();
                                assert_eq!(
                                    response.body().deserialize::<String>().unwrap(),
                                    request
                                );
                            }
                        }
                        "unloadScript" => {
                            assert_eq!(
                                call.body().deserialize::<String>().unwrap(),
                                "org.othersky.Windows"
                            );
                            bus.reply(&header, &true).await.unwrap();
                            if unloaded {
                                return;
                            }
                            unloaded = true;
                        }
                        _ => panic!("unexpected request"),
                    }
                }
                panic!("did not unload script")
            });
    });
    start.recv_timeout(Duration::from_secs(2)).unwrap();
    let mut windows = open(Desktop::Kde).unwrap();
    assert_eq!(windows.focused(), Target::App("konsole".into()));
    assert_eq!(windows.at([-10, 5]), Target::App("editor".into()));
    drop(windows);
    peer.join().unwrap();
}
