use super::*;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use tempfile::{TempDir, tempdir};

fn fixture(format: Format, text: &str) -> (TempDir, File) {
    let dir = tempdir().unwrap();
    let home = dir.path().to_owned();
    let target = home.join(if format == Format::Lua {
        "actual.lua"
    } else {
        "actual"
    });
    fs::write(&target, text).unwrap();
    fs::set_permissions(&target, fs::Permissions::from_mode(0o640)).unwrap();
    let link = home.join(if format == Format::Lua {
        "config.lua"
    } else {
        "config"
    });
    symlink(&target, &link).unwrap();
    (dir, File::new(home, link, format).unwrap())
}
fn requested() -> Owned {
    Owned {
        keys: ["Ctrl+Alt+G".into(), String::new()],
        login: true,
        command: "/tmp/example dir/othersky".into(),
    }
}
fn install(file: &File, next: &Owned, check: impl FnOnce() -> Result<()>) -> Result<()> {
    let e = file.inspect()?;
    let (new, extra) = file.render(&e, next)?;
    file.transaction(&e.main, &new, e.extra.as_deref(), extra.as_deref(), check)
}
#[test]
fn add_change_and_remove_preserve_comments_links_modes_and_the_final_newline() {
    for (format, original) in [
        (
            Format::Niri,
            "// my settings\nbinds { Alt+F4 { close-window; }; }\n",
        ),
        (
            Format::Legacy,
            "// binds { }\nrecent-windows { binds { Mod+Tab { next-window; }; }; }\nbinds { Alt+F4 { close-window; }; }",
        ),
        (Format::Legacy, "// no keys yet"),
        (
            Format::Sway,
            "# user\nset $mod Mod4\nbindsym $mod+t exec foot",
        ),
        (Format::Lua, "-- my desktop\n"),
        (Format::Hypr, "# my desktop"),
    ] {
        let (_dir, file) = fixture(format, original);
        let owner = file.path.metadata().unwrap();
        let mut next = requested();
        if matches!(format, Format::Lua | Format::Hypr) {
            next.keys = Default::default()
        }
        install(&file, &next, || Ok(())).unwrap();
        let added = file.inspect().unwrap();
        assert_eq!(added.owned, next);
        assert_eq!(added.base, original);
        if !next.keys[0].is_empty() {
            next.keys[0] = "Ctrl+Shift+F1".into();
            install(&file, &next, || Ok(())).unwrap();
            assert_eq!(file.inspect().unwrap().owned, next);
            if format != Format::Legacy {
                assert_eq!(fs::read_to_string(&file.path).unwrap(), added.main);
            }
        }
        install(&file, &Owned::default(), || Ok(())).unwrap();
        assert_eq!(fs::read_to_string(&file.path).unwrap(), original);
        assert_eq!(
            fs::read_to_string(file.path.with_added_extension("othersky.bak")).unwrap(),
            original
        );
        assert!(file.source.is_symlink());
        assert!(!file.extra.exists());
        let after = file.path.metadata().unwrap();
        assert_eq!(
            (after.mode(), after.uid(), after.gid()),
            (owner.mode(), owner.uid(), owner.gid())
        );
    }
}
#[test]
fn validation_failures_undo_both_writes() {
    for format in [Format::Legacy, Format::Niri, Format::Sway] {
        let (_dir, file) = fixture(format, "");
        let failure = || anyhow::bail!("invalid");
        assert!(install(&file, &requested(), failure).is_err());
        assert_eq!(fs::read_to_string(&file.path).unwrap(), "");
        assert!(!file.extra.exists());
        install(&file, &requested(), || Ok(())).unwrap();
        let before = file.inspect().unwrap();
        let changed = Owned {
            login: false,
            ..requested()
        };
        assert!(install(&file, &changed, failure).is_err());
        assert!(install(&file, &Owned::default(), failure).is_err());
        let after = file.inspect().unwrap();
        assert_eq!((before.main, before.extra), (after.main, after.extra));
    }
}
/// Runs again in a process of its own, because the pretend Niri has to come first on the PATH.
#[test]
fn an_old_niri_without_the_reload_action_takes_the_line() {
    let name = "an_old_niri_without_the_reload_action_takes_the_line";
    if std::env::var_os("OLD_NIRI").is_none() {
        let bin = tempdir().unwrap();
        let niri = bin.path().join("niri");
        // `validate -c FILE` reads the file, and anything else is a command it doesn't know.
        fs::write(
            &niri,
            "#!/bin/sh\n[ \"$1\" = validate ] && ! grep -q broken \"$3\"\n",
        )
        .unwrap();
        fs::set_permissions(&niri, fs::Permissions::from_mode(0o755)).unwrap();
        let path = format!("{}:/usr/bin:/bin", bin.path().display());
        let out = Command::new(std::env::current_exe().unwrap())
            .args([name, "--nocapture"])
            .env("OLD_NIRI", "1")
            .env("PATH", path)
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&out.stdout);
        assert!(out.status.success() && said.contains("1 passed"), "{said}");
        return;
    }
    let (_dir, file) = fixture(Format::Legacy, "binds {}\n");
    let e = file.inspect().unwrap();
    file.save(&e, &requested()).unwrap();
    assert_eq!(file.inspect().unwrap().owned, requested());
    let (_dir, file) = fixture(Format::Legacy, "// broken\n");
    assert!(file.save(&file.inspect().unwrap(), &requested()).is_err());
    assert_eq!(fs::read_to_string(&file.path).unwrap(), "// broken\n");
}
#[test]
fn reads_system_bindings_but_never_edits_an_external_file() {
    let (dir, file) = fixture(
        Format::Niri,
        "// binds {}\ninclude \"other.kdl\"\n/-binds { Alt+Y { quit; }; }\n",
    );
    let other = dir.path().join("other.kdl");
    fs::write(&other, "binds { Shift+Control+x { quit; }; }\n").unwrap();
    let e = file.inspect().unwrap();
    assert!(e.scan.bound("Ctrl+Shift+X").is_some());
    assert!(!e.scan.bound("Alt+Y").is_some());
    let external = tempdir().unwrap();
    let path = external.path().join("other");
    fs::write(&path, "binds { Alt+F9 { quit; }; }").unwrap();
    fs::remove_file(&other).unwrap();
    symlink(&path, &other).unwrap();
    assert!(file.inspect().unwrap().scan.bound("Alt+F9").is_some());
    assert!(File::new(dir.path().into(), other, Format::Niri).is_err());
    assert_eq!(
        fs::read_to_string(path).unwrap(),
        "binds { Alt+F9 { quit; }; }"
    );
    let (_dir, file) = fixture(
        Format::Sway,
        "set $mod Mod4\nbindsym --release $mod+Ctrl+x exec foot",
    );
    assert!(file.inspect().unwrap().scan.bound("Ctrl+Super+X").is_some());
}
fn set(keys: &str) -> Row {
    Row {
        keys: keys.into(),
        state: State::Set(keys.into()),
    }
}
fn asked(last: [Row; 2]) -> Config {
    let desktop = Desktop::Sway;
    Config { desktop, last }
}
fn pair(a: &str, b: &str) -> Pair {
    [a, b].map(String::from)
}
#[test]
fn a_line_the_person_added_is_ours() {
    for (format, by_name, by_path, foreign) in [
        (
            Format::Sway,
            "bindsym Ctrl+Alt+a exec othersky --toggle",
            "bindsym --no-repeat Ctrl+Alt+m exec --no-startup-id '/home/a b/othersky' --mute",
            "bindsym Ctrl+Alt+z exec othersky-other --toggle",
        ),
        (
            Format::Niri,
            "Ctrl+Alt+A { spawn \"othersky\" \"--toggle\"; }",
            "Ctrl+Alt+M repeat=false { spawn-sh \"'/home/a b/othersky' --mute\"; }",
            "Ctrl+Alt+Z { spawn \"othersky\"; }",
        ),
    ] {
        let mut text = format!("{by_name}\n{by_path}\n{foreign}\n");
        if format == Format::Niri {
            text = format!("binds {{\n{text}}}\n");
        }
        let (_dir, file) = fixture(format, &text);
        let new = asked(Default::default());
        let [a, m] = ["Ctrl+Alt+A", "Ctrl+Alt+M"];
        assert_eq!(
            new.ask(&file, &pair(a, m), false),
            [State::Set(a.into()), State::Set(m.into())]
        );
        // The same line with the other option, and somebody else's.
        assert_eq!(
            new.ask(&file, &pair(m, a), false),
            [const { State::Taken }; 2]
        );
        assert_eq!(
            new.ask(&file, &pair("Ctrl+Alt+Z", ""), true),
            [State::Taken, State::NotSet]
        );
        // Theirs to take out, so clearing it says which line.
        let states = asked([set(a), set(m)]).ask(&file, &pair("", ""), false);
        for (state, line) in states.iter().zip([by_name, by_path]) {
            let State::Stays(shown) = state else {
                panic!("{state:?}")
            };
            assert_eq!(shown.text, line);
            assert_eq!(shown.file.as_ref(), Some(&file.source));
        }
        assert_eq!(fs::read_to_string(&file.path).unwrap(), text);
    }
}
#[test]
fn a_line_that_could_not_be_removed_is_shown() {
    let (_dir, file) = fixture(Format::Sway, "default_border none\n");
    install(&file, &requested(), || Ok(())).unwrap();
    let added = file.inspect().unwrap();
    let clear = || {
        let mut config = asked([set("Ctrl+Alt+G"), Row::default()]);
        let states = config.ask(&file, &pair("", ""), false);
        let State::Stays(line) = &states[0] else {
            panic!("{states:?}")
        };
        assert!(
            line.text
                .starts_with("bindsym --no-repeat Ctrl+Alt+g exec ")
        );
        assert_eq!(line.file.as_ref(), Some(&file.extra));
        let State::Stays(line) = forget_login(&file) else {
            panic!("the startup line is still there")
        };
        assert_eq!(line.text, "exec '/tmp/example dir/othersky' --login");
        config.last[0] = Row::default();
        assert_eq!(config.ask(&file, &pair("", ""), false)[0], State::NotSet);
    };
    // It can't be written.
    fs::set_permissions(&file.path, fs::Permissions::from_mode(0o444)).unwrap();
    clear();
    // It can't be read.
    fs::set_permissions(&file.path, fs::Permissions::from_mode(0o644)).unwrap();
    fs::write(&file.path, format!("{}include missing\n", added.main)).unwrap();
    assert!(file.inspect().is_err());
    clear();
    // Nothing of ours is left once it's out.
    fs::write(&file.path, &added.main).unwrap();
    install(&file, &Owned::default(), || Ok(())).unwrap();
    assert_eq!(forget_login(&file), State::NotSet);
}
#[test]
fn refuses_unowned_or_broken_configs() {
    let (_dir, file) = fixture(Format::Niri, "binds {");
    assert!(file.inspect().is_err());
    fs::write(&file.path, "").unwrap();
    fs::set_permissions(&file.path, fs::Permissions::from_mode(0o444)).unwrap();
    assert!(!file.allowed());
    fs::write(&file.extra, "belongs to somebody else").unwrap();
    assert!(file.inspect().is_err());
}
#[test]
#[ignore = "needs niri, sway and Hyprland"]
fn validate_on_real_desktops() {
    for (format, text) in [
        (Format::Niri, "binds { Alt+F4 { close-window; }; }\n"),
        (Format::Legacy, "binds {}\n"),
        (Format::Sway, "default_border none\n"),
        (Format::Lua, "-- config\n"),
    ] {
        let (_dir, file) = fixture(format, text);
        let mut next = requested();
        if format == Format::Lua {
            next.keys = Default::default()
        }
        eprintln!("{format:?}");
        file.validate().unwrap();
        install(&file, &next, || file.validate()).unwrap();
        install(&file, &Owned::default(), || file.validate()).unwrap();
    }
}

#[test]
#[ignore = "packaged Sway and Hyprland, extracted Niri default, no desktop reload"]
fn stock_configs() {
    let mut bad = vec![];
    for (format, path) in [
        (Format::Sway, "/etc/sway/config"),
        (
            Format::Niri,
            std::env::var("NIRI_DEFAULT_CONFIG").unwrap().as_str(),
        ),
        (Format::Lua, "/usr/share/hypr/hyprland.lua"),
    ] {
        let original = fs::read_to_string(path).unwrap();
        let home = tempdir().unwrap();
        let source = home.path().join(match format {
            Format::Sway => ".config/sway/config",
            Format::Niri => ".config/niri/config.kdl",
            Format::Lua => ".config/hypr/hyprland.lua",
            _ => unreachable!(),
        });
        fs::create_dir_all(source.parent().unwrap()).unwrap();
        fs::write(&source, &original).unwrap();
        let file = File::new(home.path().to_owned(), source, format).unwrap();
        let mut next = requested();
        if format == Format::Lua {
            next.keys = Default::default()
        }
        let check = || file.validate();
        let result = file
            .inspect()
            .and_then(|_| check())
            .and_then(|_| install(&file, &next, check))
            .and_then(|_| install(&file, &Owned::default(), check));
        eprintln!("{format:?} {result:?}");
        if result.is_err() {
            bad.push(format)
        }
        assert_eq!(fs::read_to_string(&file.source).unwrap(), original);
    }
    assert!(bad.is_empty(), "{bad:?}");
}

#[test]
fn layered_sway_config_checks_modes_and_protects_the_system_copy() {
    let external = tempdir().unwrap();
    let system = external.path().join("vendor.conf");
    let content = "set $mod Mod4\nbindsym $mod+Return exec foot\nmode resize {\n bindsym Ctrl+h resize shrink width 10px\n}\n";
    fs::write(&system, content).unwrap();
    let (_dir, file) = fixture(
        Format::Sway,
        &format!("include {}/*.conf\n", external.path().display()),
    );
    let e = file.inspect().unwrap();
    assert!(e.scan.bound("Super+Return").is_some());
    assert!(!e.scan.bound("Ctrl+H").is_some());
    assert!(e.scan.in_mode("Ctrl+H"));
    install(&file, &requested(), || Ok(())).unwrap();
    install(&file, &Owned::default(), || Ok(())).unwrap();
    assert_eq!(fs::read_to_string(system).unwrap(), content);
}
