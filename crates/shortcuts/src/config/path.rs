use super::{File, Format};
use anyhow::{Context, Result, ensure};
use othersky_core::Desktop;
use std::{
    env, fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    process::Command,
};

fn inside(home: &Path, path: &Path) -> Result<PathBuf> {
    let real = path.canonicalize()?;
    ensure!(real.starts_with(home), "Config outside your home");
    Ok(real)
}

pub(super) fn can_write(path: &Path) -> bool {
    let Ok(m) = path.metadata() else { return false };
    let Ok(me) = fs::metadata("/proc/self") else {
        return false;
    };
    m.uid() == me.uid() && m.mode() & 0o200 != 0 && (m.is_dir() || (m.is_file() && m.nlink() == 1))
}

fn running_config(pid: u32, program: &str) -> Result<Option<PathBuf>> {
    let proc = PathBuf::from(format!("/proc/{pid}"));
    ensure!(
        proc.metadata()?.uid() == fs::metadata("/proc/self")?.uid(),
        "Another session"
    );
    ensure!(
        fs::read_to_string(proc.join("comm"))?.trim() == program,
        "Unknown compositor"
    );
    let args = fs::read(proc.join("cmdline"))?;
    let args = std::str::from_utf8(&args)?.split('\0').collect::<Vec<_>>();
    let arg = args.windows(2).find_map(|a| match a[0] {
        "--config" | "-c" => Some(a[1]),
        s => s
            .strip_prefix("--config=")
            .or_else(|| s.strip_prefix("-c").filter(|s| !s.is_empty())),
    });
    // Hyprland may protect /proc/PID/cwd even for the same user.
    let resolve = |path: &Path| -> std::io::Result<PathBuf> {
        if path.is_absolute() {
            Ok(path.to_owned())
        } else {
            Ok(proc.join("cwd").read_link()?.join(path))
        }
    };
    if let Some(s) = arg {
        return Ok(Some(resolve(Path::new(s))?));
    }
    // Niri removes NIRI_CONFIG before starting apps. Its initial environment
    // still has the value from login, which can differ from our own.
    if program == "niri" {
        use std::{
            io::{BufRead, BufReader},
            os::unix::ffi::OsStrExt,
        };
        let initial = BufReader::new(fs::File::open(proc.join("environ"))?);
        for entry in initial.split(0) {
            let entry = entry?;
            if let Some(name) = entry.strip_prefix(b"NIRI_CONFIG=")
                && !name.is_empty()
            {
                return Ok(Some(resolve(Path::new(std::ffi::OsStr::from_bytes(name)))?));
            }
        }
    }
    Ok(None)
}

fn json(cmd: &str, args: &[&str]) -> Result<serde_json::Value> {
    let out = Command::new(cmd).args(args).output()?;
    ensure!(out.status.success(), "Desktop not available");
    Ok(serde_json::from_slice(&out.stdout)?)
}

impl File {
    pub fn discover(desktop: Desktop) -> Result<Self> {
        let home = env::home_dir().context("No home")?.canonicalize()?;
        let dir = env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| home.join(".config"));
        let (source, format) = match desktop {
            Desktop::Niri => {
                let socket = env::var("NIRI_SOCKET")?;
                let pid = socket
                    .strip_suffix(".sock")
                    .and_then(|s| s.rsplit('.').next())
                    .context("No Niri PID")?
                    .parse()?;
                let path = running_config(pid, "niri")?
                    .or_else(|| {
                        env::var_os("NIRI_CONFIG")
                            .filter(|p| !p.is_empty())
                            .map(PathBuf::from)
                    })
                    .unwrap_or_else(|| dir.join("niri/config.kdl"));
                let v = json("niri", &["msg", "-j", "version"])?;
                let version = v["compositor"]
                    .as_str()
                    .context("No version")?
                    .trim_start_matches('v');
                let mut parts = version.split(|c: char| !c.is_ascii_digit());
                let pair = (
                    parts.next().unwrap_or("").parse::<u32>()?,
                    parts.next().unwrap_or("").parse::<u32>()?,
                );
                (
                    path,
                    if pair < (25, 11) {
                        Format::Legacy
                    } else {
                        Format::Niri
                    },
                )
            }
            Desktop::Sway => {
                let v = json("swaymsg", &["-r", "-t", "get_version"])?;
                (
                    PathBuf::from(
                        v["loaded_config_file_name"]
                            .as_str()
                            .context("No Sway config")?,
                    ),
                    Format::Sway,
                )
            }
            Desktop::Hyprland => {
                let id = env::var("HYPRLAND_INSTANCE_SIGNATURE")?;
                let v = json("hyprctl", &["-j", "instances"])?;
                let pid = v
                    .as_array()
                    .and_then(|a| a.iter().find(|o| o["instance"] == id))
                    .and_then(|o| o["pid"].as_u64())
                    .context("No Hyprland instance")?;
                let path = running_config(pid.try_into()?, "Hyprland")?.unwrap_or_else(|| {
                    let lua = dir.join("hypr/hyprland.lua");
                    if lua.is_file() {
                        lua
                    } else {
                        dir.join("hypr/hyprland.conf")
                    }
                });
                let lua = path.extension().is_some_and(|s| s == "lua");
                (path, if lua { Format::Lua } else { Format::Hypr })
            }
            _ => anyhow::bail!("No config"),
        };
        Self::new(home, source, format)
    }
    pub fn new(home: PathBuf, source: PathBuf, format: Format) -> Result<Self> {
        let path = inside(&home, &source)?;
        ensure!(path.is_file(), "No desktop config");
        let extra = path.with_file_name(match format {
            Format::Legacy | Format::Niri => "othersky.kdl",
            Format::Sway => "othersky.sway",
            Format::Hypr => "othersky.conf",
            Format::Lua => "othersky.lua",
        });
        ensure!(extra != path, "Choose another config name");
        Ok(Self {
            home,
            path,
            source,
            format,
            extra,
        })
    }
}
