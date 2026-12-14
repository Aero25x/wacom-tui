//! Config file: `$XDG_CONFIG_HOME/wacom-tui/config.toml` (default `~/.config/wacom-tui/config.toml`).
//!
//! ```toml
//! [buttons]            # default profile: input name -> action text
//! BTN_0 = "ctrl+z"
//! RING_CW = "bracketright"
//!
//! [apps.krita]         # per-app overrides, key = lowercase window class
//! BTN_0 = "ctrl+shift+z"
//!
//! [tablet]
//! manage = true        # the daemon applies these Hyprland device settings
//! output = "eDP-1"
//! keep_aspect = true
//! area_percent = 100
//! left_handed = false
//! relative = false
//!
//! [ring]
//! step = 6             # ring positions (of 72) per trigger
//!
//! [layout]             # taught with `L` in the TUI
//! slots = ["BTN_1", "BTN_2"]
//! center = "BTN_0"
//! ```

use crate::action::Action;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::{env, fs, io};

pub const RING_CW: &str = "RING_CW";
pub const RING_CCW: &str = "RING_CCW";
/// `tablet.output` value meaning "whichever monitor has focus right now".
pub const OUTPUT_ACTIVE: &str = "@active";
/// Pseudo input in the TUI list: the ring speed of the current profile.
pub const RING_SPEED: &str = "RING_SPEED";
/// Ring positions per press, slowest to fastest (72 positions make a turn: 6 to 72 presses per turn).
pub const RING_STEPS: [u32; 7] = [12, 8, 6, 4, 3, 2, 1];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct TabletCfg {
    pub manage: bool,
    pub output: String,
    pub keep_aspect: bool,
    pub area_percent: u32,
    pub left_handed: bool,
    pub relative: bool,
}

impl Default for TabletCfg {
    fn default() -> Self {
        TabletCfg { manage: false, output: String::new(), keep_aspect: true, area_percent: 100, left_handed: false, relative: false }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct RingCfg {
    pub step: u32,
    /// Per-app overrides, key = lowercase window class.
    pub apps: BTreeMap<String, u32>,
}

impl Default for RingCfg {
    fn default() -> Self {
        RingCfg { step: 6, apps: BTreeMap::new() }
    }
}

/// Where the physical keys sit, taught once with `L`: slots top to bottom, plus the ring's center button.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct LayoutCfg {
    pub slots: Vec<String>,
    pub center: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Config {
    pub buttons: BTreeMap<String, String>,
    pub apps: BTreeMap<String, BTreeMap<String, String>>,
    pub tablet: TabletCfg,
    pub ring: RingCfg,
    pub layout: LayoutCfg,
}

pub fn config_path() -> PathBuf {
    let base = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from(".config"));
    base.join("wacom-tui").join("config.toml")
}

impl Config {
    pub fn parse(text: &str) -> Result<Config, String> {
        toml::from_str(text).map_err(|e| e.to_string())
    }

    /// Missing file is fine (defaults); a broken file is an error the caller must show.
    pub fn load(path: &Path) -> Result<Config, String> {
        match fs::read_to_string(path) {
            Ok(t) => Config::parse(&t).map_err(|e| format!("{}: {e}", path.display())),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Config::default()),
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
    }

    /// Write atomically (temp file in the same directory, then rename).
    pub fn save(&self, path: &Path) -> io::Result<()> {
        let text = toml::to_string_pretty(self).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("toml.tmp");
        fs::write(&tmp, text)?;
        fs::rename(&tmp, path)
    }

    /// Set or clear one input in a profile. An empty app profile is removed only by `remove_app`.
    pub fn set(&mut self, app: Option<&str>, input: &str, action: Option<&Action>) {
        let map = match app {
            None => &mut self.buttons,
            Some(a) => self.apps.entry(a.to_string()).or_default(),
        };
        match action {
            Some(a) => {
                map.insert(input.to_string(), a.to_string());
            }
            None => {
                map.remove(input);
            }
        }
    }

    pub fn add_app(&mut self, class: &str) -> String {
        let key = class.trim().to_lowercase();
        self.apps.entry(key.clone()).or_default();
        key
    }

    pub fn remove_app(&mut self, class: &str) {
        self.apps.remove(class);
        self.ring.apps.remove(class);
    }

    /// Ring step of a profile, and whether it is inherited from the default one.
    pub fn ring_step(&self, app: Option<&str>) -> (u32, bool) {
        match app.and_then(|a| self.ring.apps.get(a)) {
            Some(s) => (*s, false),
            None => (self.ring.step, app.is_some()),
        }
    }

    /// Set the ring step of a profile; `None` removes an app override (the default profile resets to 6).
    pub fn set_ring_step(&mut self, app: Option<&str>, step: Option<u32>) {
        match (app, step) {
            (None, s) => self.ring.step = s.unwrap_or(6),
            (Some(a), Some(s)) => {
                self.ring.apps.insert(a.to_string(), s);
            }
            (Some(a), None) => {
                self.ring.apps.remove(a);
            }
        }
    }

    /// Parsed, ready-to-use form for the daemon. Invalid entries are reported, not fatal.
    pub fn compile(&self) -> (Compiled, Vec<String>) {
        let mut problems = Vec::new();
        let mut parse_map = |label: &str, m: &BTreeMap<String, String>| {
            let mut out = HashMap::new();
            for (input, text) in m {
                match Action::parse(text) {
                    Ok(a) => {
                        out.insert(input.clone(), a);
                    }
                    Err(e) => problems.push(format!("[{label}] {input} = {text:?}: {e}")),
                }
            }
            out
        };
        let default = parse_map("buttons", &self.buttons);
        let mut apps = HashMap::new();
        for (class, m) in &self.apps {
            apps.insert(class.to_lowercase(), parse_map(&format!("apps.{class}"), m));
        }
        let ring_apps = self.ring.apps.iter().map(|(k, v)| (k.to_lowercase(), *v)).collect();
        (Compiled { default, apps, ring_default: self.ring.step, ring_apps }, problems)
    }
}

#[derive(Debug, Default)]
pub struct Compiled {
    default: HashMap<String, Action>,
    apps: HashMap<String, HashMap<String, Action>>,
    ring_default: u32,
    ring_apps: HashMap<String, u32>,
}

impl Compiled {
    /// Ring step for the focused window's profile.
    pub fn ring_step(&self, class: Option<&str>) -> u32 {
        class.and_then(|c| self.ring_apps.get(&c.to_lowercase())).copied().unwrap_or(self.ring_default)
    }

    /// App profile wins for the inputs it defines; everything else falls back to the default profile.
    pub fn lookup(&self, class: Option<&str>, input: &str) -> Option<&Action> {
        if let Some(c) = class {
            if let Some(a) = self.apps.get(&c.to_lowercase()).and_then(|m| m.get(input)) {
                return Some(a);
            }
        }
        self.default.get(input)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_file_gives_defaults() {
        let c = Config::parse("").unwrap();
        assert_eq!(c, Config::default());
        assert_eq!(c.tablet.area_percent, 100);
        assert!(!c.tablet.manage);
        assert_eq!(c.ring.step, 6);
    }

    #[test]
    fn round_trip_with_dotted_class_names() {
        let mut c = Config::default();
        c.set(None, "BTN_0", Some(&Action::parse("ctrl+z").unwrap()));
        c.set(Some("org.kde.krita"), "BTN_0", Some(&Action::parse("!notify-send hi").unwrap()));
        c.tablet.output = "eDP-1".into();
        let text = toml::to_string_pretty(&c).unwrap();
        assert_eq!(Config::parse(&text).unwrap(), c);
    }

    #[test]
    fn app_profile_overrides_only_what_it_defines() {
        let c = Config::parse(
            r#"
            [buttons]
            BTN_0 = "ctrl+z"
            BTN_1 = "e"
            [apps.krita]
            BTN_0 = "ctrl+shift+z"
            "#,
        )
        .unwrap();
        let (k, problems) = c.compile();
        assert!(problems.is_empty());
        assert_eq!(k.lookup(Some("Krita"), "BTN_0").unwrap().to_string(), "ctrl+shift+z");
        assert_eq!(k.lookup(Some("krita"), "BTN_1").unwrap().to_string(), "e");
        assert_eq!(k.lookup(Some("firefox"), "BTN_0").unwrap().to_string(), "ctrl+z");
        assert_eq!(k.lookup(None, "BTN_0").unwrap().to_string(), "ctrl+z");
        assert!(k.lookup(None, "BTN_9").is_none());
    }

    #[test]
    fn bad_actions_are_reported_but_do_not_break_the_rest() {
        let c = Config::parse("[buttons]\nBTN_0 = \"nope+z\"\nBTN_1 = \"e\"\n").unwrap();
        let (k, problems) = c.compile();
        assert_eq!(problems.len(), 1);
        assert!(k.lookup(None, "BTN_0").is_none());
        assert!(k.lookup(None, "BTN_1").is_some());
    }

    #[test]
    fn broken_toml_is_an_error() {
        assert!(Config::parse("[buttons\n").is_err());
    }

    #[test]
    fn ring_step_per_profile() {
        let mut c = Config::default();
        assert_eq!(c.ring_step(None), (6, false));
        assert_eq!(c.ring_step(Some("brave-browser")), (6, true));
        c.set_ring_step(Some("brave-browser"), Some(2));
        c.set_ring_step(None, Some(4));
        assert_eq!(c.ring_step(Some("brave-browser")), (2, false));
        assert_eq!(c.ring_step(Some("krita")), (4, true));
        let text = toml::to_string_pretty(&c).unwrap();
        let back = Config::parse(&text).unwrap();
        assert_eq!(back, c);
        let (k, _) = back.compile();
        assert_eq!(k.ring_step(Some("Brave-Browser")), 2);
        assert_eq!(k.ring_step(Some("kitty")), 4);
        assert_eq!(k.ring_step(None), 4);
        c.set_ring_step(Some("brave-browser"), None);
        c.set_ring_step(None, None);
        assert_eq!(c.ring_step(Some("brave-browser")), (6, true));
        c.add_app("x");
        c.set_ring_step(Some("x"), Some(1));
        c.remove_app("x");
        assert!(c.ring.apps.is_empty());
    }

    #[test]
    fn clearing_an_input() {
        let mut c = Config::default();
        c.set(None, "BTN_0", Some(&Action::parse("e").unwrap()));
        c.set(None, "BTN_0", None);
        assert!(c.buttons.is_empty());
    }
}
