//! `wacom-tui daemon`: reads the pad, runs the mapped actions, keeps tablet settings applied.
//! Start it from Hyprland: `exec-once = wacom-tui daemon`.

use crate::action::Action;
use crate::config::{self, Compiled, Config, OUTPUT_ACTIVE, RING_CCW, RING_CW};
use crate::device::{self, Device};
use crate::evdev::{Hub, InputEvent, Msg, EV_ABS, EV_KEY};
use crate::ring::{Ring, Turn};
use crate::{hypr, tablet};
use std::process::{Command, Stdio};
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant, SystemTime};
use std::{fs, thread};

fn log(msg: &str) {
    eprintln!("wacom-tui: {msg}");
}

/// Run a shell command detached; a helper thread reaps it so no zombies pile up.
fn spawn_command(cmd: &str) -> Result<(), String> {
    let mut child = Command::new("sh")
        .arg("-c")
        .arg(cmd)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

pub fn execute(action: &Action) -> Result<(), String> {
    match action {
        Action::Shortcut(_) => hypr::send_shortcut(action),
        Action::Command(c) => spawn_command(c),
    }
}

struct State {
    compiled: Compiled,
    cfg: Config,
    ring: Ring,
    mtime: Option<SystemTime>,
    tablets: Vec<String>,
    /// Class of the focused window, kept current by Hyprland events (no query per press).
    class: Option<String>,
    /// Tablets as Hyprland reports them (name, width mm, height mm); refreshed on reload/hotplug only.
    hypr_tablets: Vec<(String, f64, f64)>,
    applied: tablet::Applied,
    verbose: bool,
}

fn mtime(path: &std::path::Path) -> Option<SystemTime> {
    fs::metadata(path).and_then(|m| m.modified()).ok()
}

impl State {
    fn load(path: &std::path::Path, verbose: bool) -> Result<State, String> {
        let cfg = Config::load(path)?;
        let (compiled, problems) = cfg.compile();
        for p in problems {
            log(&format!("config: {p}"));
        }
        let ring = Ring::new(cfg.ring.step);
        Ok(State { compiled, cfg, ring, mtime: mtime(path), tablets: Vec::new(), class: None, hypr_tablets: Vec::new(), applied: tablet::Applied::new(), verbose })
    }

    /// Pick up edits made by the TUI (or by hand). A broken file keeps the old mapping.
    fn reload_if_changed(&mut self, path: &std::path::Path) -> bool {
        let now = mtime(path);
        if now == self.mtime {
            return false;
        }
        self.mtime = now;
        match Config::load(path) {
            Ok(cfg) => {
                let (compiled, problems) = cfg.compile();
                for p in problems {
                    log(&format!("config: {p}"));
                }
                self.compiled = compiled;
                self.cfg = cfg;
                self.sync_ring();
                log("config reloaded");
                true
            }
            Err(e) => {
                log(&format!("config not reloaded, keeping the old one: {e}"));
                false
            }
        }
    }

    /// The ring speed follows the focused window's profile.
    fn sync_ring(&mut self) {
        let step = self.compiled.ring_step(self.class.as_deref());
        self.ring.set_step(step);
    }

    fn fire(&self, input: &str) {
        let class = self.class.clone();
        let Some(action) = self.compiled.lookup(class.as_deref(), input) else {
            if self.verbose {
                log(&format!("{input}: nothing mapped (window: {})", class.as_deref().unwrap_or("none")));
            }
            return;
        };
        if self.verbose {
            log(&format!("{input} -> {} (window: {})", action.describe(), class.as_deref().unwrap_or("none")));
        }
        if let Err(e) = execute(action) {
            log(&format!("{input}: {} failed: {e}", action.describe()));
        }
    }

    fn handle(&mut self, ev: InputEvent) {
        match (ev.kind, ev.code) {
            (EV_KEY, code) if ev.value == 1 && device::is_pad_button(code) => {
                self.fire(&device::button_name(code));
            }
            (EV_ABS, device::ABS_WHEEL) => {
                if let Some((turn, n)) = self.ring.feed(ev.value) {
                    let name = if turn == Turn::Clockwise { RING_CW } else { RING_CCW };
                    for _ in 0..n.min(8) {
                        self.fire(name);
                    }
                }
            }
            _ => {}
        }
    }

    /// Returns false when it should be tried again (Hyprland may not know a freshly plugged tablet yet).
    /// `refresh` re-reads the tablet list and forgets what was sent (after a reload or hotplug);
    /// without it only the options that changed are sent, which is what a focus switch needs.
    fn apply_tablet(&mut self, refresh: bool) -> bool {
        if !self.cfg.tablet.manage {
            return true;
        }
        let started = Instant::now();
        if refresh || self.hypr_tablets.is_empty() {
            self.applied.clear();
            self.hypr_tablets = hypr::tablet_sizes();
        }
        match tablet::apply_with(&self.cfg.tablet, &self.hypr_tablets, &hypr::monitors(), &mut self.applied) {
            Ok((n, sent)) => {
                if refresh || self.verbose {
                    log(&format!("tablet settings applied to {n} device(s), {sent} option(s) sent in {} ms", started.elapsed().as_millis()));
                }
                true
            }
            Err(e) => {
                self.hypr_tablets.clear();
                log(&format!("tablet settings not applied (will retry): {e}"));
                false
            }
        }
    }
}

fn tablet_names(devices: &[Device]) -> Vec<String> {
    let mut v: Vec<String> = devices.iter().map(|d| d.name.clone()).collect();
    v.sort();
    v
}

pub fn run(verbose: bool) -> Result<(), String> {
    if !hypr::available() {
        return Err("Hyprland is not running (no socket in $XDG_RUNTIME_DIR/hypr)".into());
    }
    let path = config::config_path();
    let mut st = State::load(&path, verbose)?;
    let mut hub = Hub::new();

    // Hyprland events: config reloads and monitor changes re-apply the tablet settings,
    // a focus change moves the tablet to the newly focused monitor.
    let tx = hub.sender();
    thread::spawn(move || {
        let _ = hypr::watch_events(|name, data| {
            let msg = match name {
                "configreloaded" | "monitoradded" | "monitorremoved" => Msg::Reload,
                "activewindow" => Msg::Window(data.split(',').next().unwrap_or("").to_string()),
                "focusedmon" => Msg::Focus(data.split(',').next().unwrap_or("").to_string()),
                _ => return,
            };
            let _ = tx.send(msg);
        });
        // The event socket closed: Hyprland is gone, so is this session.
        log("Hyprland closed its socket, exiting");
        std::process::exit(0);
    });

    st.class = hypr::active_class();
    st.sync_ring();
    let devices = hub.rescan();
    st.tablets = tablet_names(&devices);
    log(&format!("started, config {}", path.display()));
    let mut pending = !st.apply_tablet(true);

    let mut last_scan = Instant::now();
    let mut last_focus = String::new();
    let mut reapply = false;
    let mut refresh = false;
    loop {
        // sleep until the next scan; a pad or Hyprland event wakes it earlier
        let wait = Duration::from_secs(2).saturating_sub(last_scan.elapsed()).max(Duration::from_millis(20));
        match hub.rx.recv_timeout(wait) {
            Ok(Msg::Event { ev }) => st.handle(ev),
            Ok(Msg::Window(c)) => {
                st.class = (!c.is_empty()).then_some(c);
                st.sync_ring();
            }
            Ok(Msg::Reload) => {
                reapply = true;
                refresh = true;
            }
            Ok(Msg::Focus(mon)) => {
                if mon != last_focus {
                    last_focus = mon;
                    if st.cfg.tablet.manage && st.cfg.tablet.output == OUTPUT_ACTIVE {
                        reapply = true;
                    }
                }
            }
            Ok(Msg::Gone(p)) => {
                log(&format!("{} disconnected", p.display()));
                hub.forget(&p);
            }
            Ok(Msg::OpenFailed { path, error }) => {
                log(&format!("cannot open {}: {error} (is your user in the `input` group?)", path.display()));
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Err("internal channel closed".into()),
        }

        if last_scan.elapsed() >= Duration::from_secs(2) {
            last_scan = Instant::now();
            if pending {
                reapply = true;
                refresh = true;
            }
            let devices = hub.rescan();
            let names = tablet_names(&devices);
            if names != st.tablets {
                log(&format!("tablet set changed: {}", names.join(", ")));
                st.tablets = names;
                reapply = true;
                refresh = true;
            }
            if st.reload_if_changed(&path) {
                reapply = true;
                refresh = true;
            }
        }
        if reapply {
            // retried on every scan (2 s) until it works, so a replugged tablet gets its settings back
            pending = !st.apply_tablet(refresh);
            reapply = false;
            refresh = false;
        }
    }
}
