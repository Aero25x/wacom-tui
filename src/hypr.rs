//! Talk to Hyprland straight over its UNIX socket (no `hyprctl` process per call).

use crate::action::Action;
use serde::Deserialize;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;
use std::{env, fs};

fn instance_dir() -> Option<PathBuf> {
    let runtime = PathBuf::from(env::var_os("XDG_RUNTIME_DIR")?);
    let base = runtime.join("hypr");
    if let Some(sig) = env::var_os("HYPRLAND_INSTANCE_SIGNATURE") {
        return Some(base.join(sig));
    }
    // Started outside a Hyprland session (a plain tty, ssh): use the only/newest instance.
    fs::read_dir(&base)
        .ok()?
        .filter_map(|e| e.ok())
        .filter(|e| e.path().join(".socket.sock").exists())
        .max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok())
        .map(|e| e.path())
}

pub fn available() -> bool {
    instance_dir().is_some()
}

/// Send one request (e.g. `j/monitors`, `/dispatch ...`, `/keyword ...`) and return the reply text.
pub fn request(cmd: &str) -> io::Result<String> {
    let dir = instance_dir().ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "Hyprland is not running"))?;
    let mut s = UnixStream::connect(dir.join(".socket.sock"))?;
    s.set_read_timeout(Some(Duration::from_millis(1500)))?;
    s.set_write_timeout(Some(Duration::from_millis(1500)))?;
    s.write_all(cmd.as_bytes())?;
    let mut out = String::new();
    s.read_to_string(&mut out)?;
    Ok(out)
}

fn expect_ok(reply: io::Result<String>) -> Result<(), String> {
    match reply {
        Ok(r) if r.trim() == "ok" => Ok(()),
        Ok(r) => Err(r.trim().to_string()),
        Err(e) => Err(e.to_string()),
    }
}

/// Send a keyboard shortcut to the focused window.
pub fn send_shortcut(action: &Action) -> Result<(), String> {
    let args = action.hypr_shortcut_args().ok_or("not a shortcut")?;
    expect_ok(request(&format!("/dispatch sendshortcut {args}")))
}

/// Set one per-device option, e.g. `device[wacom-pen]:left_handed 1`.
pub fn set_device_option(device: &str, option: &str, value: &str) -> Result<(), String> {
    if device.contains(|c: char| c == '[' || c == ']' || c.is_control()) || value.contains('\n') {
        return Err("bad device name or value".into());
    }
    expect_ok(request(&format!("/keyword device[{device}]:{option} {value}")))
}

#[derive(Debug, Clone, PartialEq)]
pub struct Monitor {
    pub name: String,
    pub width: f64,
    pub height: f64,
    pub focused: bool,
}

#[derive(Deserialize)]
struct RawMonitor {
    name: String,
    width: f64,
    height: f64,
    #[serde(default)]
    transform: u8,
    #[serde(default)]
    focused: bool,
}

pub fn parse_monitors(json: &str) -> Vec<Monitor> {
    let raw: Vec<RawMonitor> = serde_json::from_str(json).unwrap_or_default();
    raw.into_iter()
        .map(|m| {
            // odd transforms are 90/270 degree rotations: the visible shape is swapped
            let (w, h) = if m.transform % 2 == 1 { (m.height, m.width) } else { (m.width, m.height) };
            Monitor { name: m.name, width: w, height: h, focused: m.focused }
        })
        .collect()
}

pub fn monitors() -> Vec<Monitor> {
    request("j/monitors").map(|j| parse_monitors(&j)).unwrap_or_default()
}

#[derive(Deserialize)]
struct RawWindow {
    #[serde(default)]
    class: String,
}

pub fn parse_active_class(json: &str) -> Option<String> {
    let w: RawWindow = serde_json::from_str(json).ok()?;
    (!w.class.is_empty()).then_some(w.class)
}

pub fn active_class() -> Option<String> {
    request("j/activewindow").ok().and_then(|j| parse_active_class(&j))
}

pub fn parse_client_classes(json: &str) -> Vec<String> {
    let raw: Vec<RawWindow> = serde_json::from_str(json).unwrap_or_default();
    let mut v: Vec<String> = raw.into_iter().map(|w| w.class).filter(|c| !c.is_empty()).collect();
    v.sort_by_key(|c| c.to_lowercase());
    v.dedup_by_key(|c| c.to_lowercase());
    v
}

pub fn client_classes() -> Vec<String> {
    request("j/clients").map(|j| parse_client_classes(&j)).unwrap_or_default()
}

/// Physical tablet size in mm, read from the plain-text `devices` report (the JSON has no size).
/// Returns (hyprland device name, width, height).
pub fn parse_tablet_sizes(text: &str) -> Vec<(String, f64, f64)> {
    let mut out = Vec::new();
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        let t = line.trim();
        if t.starts_with("Tablet at ") {
            if let Some(name) = lines.next().map(str::trim) {
                if let Some(size) = lines.peek().map(|l| l.trim()).and_then(|l| l.strip_prefix("size:")) {
                    let size = size.trim().trim_end_matches("mm");
                    if let Some((w, h)) = size.split_once('x') {
                        if let (Ok(w), Ok(h)) = (w.trim().parse(), h.trim().parse()) {
                            out.push((name.to_string(), w, h));
                        }
                    }
                }
            }
        }
    }
    out
}

pub fn tablet_sizes() -> Vec<(String, f64, f64)> {
    request("/devices").map(|t| parse_tablet_sizes(&t)).unwrap_or_default()
}

/// Block and call `on_event(name, data)` for every Hyprland event (`focusedmon>>DP-1,2` gives
/// `("focusedmon", "DP-1,2")`). Returns when the event socket closes (Hyprland exited).
pub fn watch_events(mut on_event: impl FnMut(&str, &str)) -> io::Result<()> {
    let dir = instance_dir().ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "Hyprland is not running"))?;
    let s = UnixStream::connect(dir.join(".socket2.sock"))?;
    for line in BufReader::new(s).lines() {
        let line = line?;
        if let Some((name, data)) = line.split_once(">>") {
            on_event(name, data);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monitors_swap_when_rotated() {
        let m = parse_monitors(
            r#"[{"name":"eDP-1","width":1920,"height":1080,"transform":0,"focused":true},
                {"name":"DP-1","width":2560,"height":1440,"transform":1}]"#,
        );
        assert_eq!((m[0].width, m[0].height), (1920.0, 1080.0));
        assert!(m[0].focused && !m[1].focused);
        assert_eq!((m[1].width, m[1].height), (1440.0, 2560.0));
        assert!(parse_monitors("garbage").is_empty());
    }

    #[test]
    fn active_window() {
        assert_eq!(parse_active_class(r#"{"class":"krita","title":"x"}"#).as_deref(), Some("krita"));
        assert_eq!(parse_active_class("{}"), None);
        assert_eq!(parse_active_class(""), None);
        assert_eq!(parse_active_class(r#"{"class":""}"#), None);
    }

    #[test]
    fn client_list_is_deduped_and_sorted() {
        let v = parse_client_classes(r#"[{"class":"kitty"},{"class":"Krita"},{"class":"kitty"},{"class":""}]"#);
        assert_eq!(v, vec!["kitty", "Krita"]);
    }

    #[test]
    fn tablet_size_from_devices_text() {
        let t = "Tablets:\n\tTablet Pad at 56142ba3cbd0 (belongs to 0 -> )\n\tTablet at 56142ba17a90:\n\t\twacom-intuos-pro-m-pen\n\t\t\tsize: 224x148mm\n\n\nTouch:\n";
        assert_eq!(parse_tablet_sizes(t), vec![("wacom-intuos-pro-m-pen".to_string(), 224.0, 148.0)]);
        assert!(parse_tablet_sizes("").is_empty());
    }

    #[test]
    fn rejects_injection_in_device_names() {
        assert!(set_device_option("a]:x 1\n/dispatch exec x", "output", "x").is_err());
        assert!(set_device_option("ok-name", "output", "a\nb").is_err());
    }
}
