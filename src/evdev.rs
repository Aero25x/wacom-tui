//! Minimal evdev reader. One blocking thread per pad, results go through a channel.
//! Pads are only ever read (never grabbed), so the compositor keeps working as before.

use crate::device::{self, Device, Kind};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::thread;

#[cfg(not(target_pointer_width = "64"))]
compile_error!("struct input_event is parsed with the 64-bit layout (24 bytes)");

pub const EV_KEY: u16 = 0x01;
pub const EV_ABS: u16 = 0x03;
const EVENT_SIZE: usize = 24;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InputEvent {
    pub kind: u16,
    pub code: u16,
    pub value: i32,
}

/// Decode one kernel `struct input_event` (16 byte timeval, u16 type, u16 code, i32 value).
pub fn decode(buf: &[u8]) -> Option<InputEvent> {
    if buf.len() < EVENT_SIZE {
        return None;
    }
    Some(InputEvent {
        kind: u16::from_le_bytes([buf[16], buf[17]]),
        code: u16::from_le_bytes([buf[18], buf[19]]),
        value: i32::from_le_bytes([buf[20], buf[21], buf[22], buf[23]]),
    })
}

#[derive(Debug)]
pub enum Msg {
    Event { ev: InputEvent },
    /// A reader stopped (unplugged device).
    Gone(PathBuf),
    /// Hyprland reloaded its config or a monitor came or went (sent by the daemon's watcher).
    Reload,
    /// Another monitor got focus.
    Focus(String),
    /// The focused window changed (its class, empty when none).
    Window(String),
    /// Could not open a pad node (usually: user is not in the `input` group).
    OpenFailed { path: PathBuf, error: String },
}

/// Keeps one reader thread per connected pad and reports hotplug through `rescan`.
pub struct Hub {
    tx: Sender<Msg>,
    pub rx: Receiver<Msg>,
    open: HashSet<PathBuf>,
    failed: HashMap<PathBuf, String>,
}

impl Hub {
    pub fn new() -> Hub {
        let (tx, rx) = channel();
        Hub { tx, rx, open: HashSet::new(), failed: HashMap::new() }
    }

    /// Re-read the device list and start readers for new pads. Returns the full tablet list.
    pub fn rescan(&mut self) -> Vec<Device> {
        let devices = device::discover();
        let live: HashSet<&Path> = devices.iter().filter_map(|d| d.event.as_deref()).collect();
        self.failed.retain(|p, _| live.contains(p.as_path()));
        for d in devices.iter().filter(|d| d.kind == Kind::Pad) {
            let Some(path) = d.event.clone() else { continue };
            if self.open.contains(&path) || self.failed.contains_key(&path) {
                continue;
            }
            match File::open(&path) {
                Ok(file) => {
                    self.open.insert(path.clone());
                    spawn_reader(file, path, self.tx.clone());
                }
                Err(e) => {
                    let error = e.to_string();
                    self.failed.insert(path.clone(), error.clone());
                    let _ = self.tx.send(Msg::OpenFailed { path, error });
                }
            }
        }
        devices
    }

    /// A sender for other event sources (the daemon's Hyprland watcher).
    pub fn sender(&self) -> Sender<Msg> {
        self.tx.clone()
    }

    /// Call when a `Gone` message arrives so the node can be reopened after replugging.
    pub fn forget(&mut self, path: &Path) {
        self.open.remove(path);
    }
}

fn spawn_reader(mut file: File, path: PathBuf, tx: Sender<Msg>) {
    thread::Builder::new()
        .name(format!("evdev {}", path.display()))
        .spawn(move || {
            let mut buf = [0u8; EVENT_SIZE * 64];
            loop {
                match file.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        for chunk in buf[..n].chunks_exact(EVENT_SIZE) {
                            if let Some(ev) = decode(chunk) {
                                if (ev.kind == EV_KEY || ev.kind == EV_ABS)
                                    && tx.send(Msg::Event { ev }).is_err()
                                {
                                    return;
                                }
                            }
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(_) => break,
                }
            }
            let _ = tx.send(Msg::Gone(path));
        })
        .expect("spawn evdev reader");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_input_event() {
        let mut raw = [0u8; 24];
        raw[16..18].copy_from_slice(&EV_KEY.to_le_bytes());
        raw[18..20].copy_from_slice(&0x100u16.to_le_bytes());
        raw[20..24].copy_from_slice(&1i32.to_le_bytes());
        assert_eq!(decode(&raw), Some(InputEvent { kind: EV_KEY, code: 0x100, value: 1 }));
    }

    #[test]
    fn decodes_negative_values_and_rejects_short_buffers() {
        let mut raw = [0u8; 24];
        raw[16..18].copy_from_slice(&EV_ABS.to_le_bytes());
        raw[20..24].copy_from_slice(&(-3i32).to_le_bytes());
        assert_eq!(decode(&raw).unwrap().value, -3);
        assert_eq!(decode(&raw[..23]), None);
    }
}
