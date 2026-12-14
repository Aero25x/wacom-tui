//! TUI state and input handling. Drawing lives in `ui.rs`.
//!
//! The main screen is one drawn tablet. The list beside it holds every setting in one cursor:
//! first the inputs (keys and ring), then the area settings.

use crate::action::Action;
use crate::config::{self, Config, RING_CCW, RING_CW, RING_SPEED, RING_STEPS};
use crate::device::{self, Device, Kind};
use crate::evdev::{Hub, InputEvent, Msg, EV_ABS, EV_KEY};
use crate::hypr::{self, Monitor};
use crate::ring::{Ring, Turn};
use crate::{presets, tablet, ui};
use ratatui::crossterm::event::{self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::crossterm::execute;
use ratatui::layout::Rect;
use ratatui::widgets::{ListState, TableState};
use ratatui::DefaultTerminal;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Tablet,
    Devices,
    Palette,
    Help,
}

impl Tab {
    pub const ALL: [Tab; 4] = [Tab::Tablet, Tab::Devices, Tab::Palette, Tab::Help];

    pub fn title(self) -> &'static str {
        match self {
            Tab::Tablet => "1 Tablet",
            Tab::Devices => "2 Devices",
            Tab::Palette => "3 HotKey Palette",
            Tab::Help => "4 Help",
        }
    }

    fn index(self) -> usize {
        Tab::ALL.iter().position(|t| *t == self).unwrap_or(0)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Info,
    Ok,
    Err,
}

pub enum Mode {
    Normal,
    /// Editing the action of the selected input. `cur` is a char index.
    Edit { buf: String, cur: usize },
    /// Choosing an open window class for a new app profile.
    PickApp { items: Vec<String> },
    /// Typing a window class by hand.
    TypeApp { buf: String },
    ConfirmRemoveApp,
    /// Teaching where the physical keys are: ring center first, then keys from top to bottom.
    Learn { center: Option<String>, center_done: bool, slots: Vec<String> },
}

/// Area settings, in the order they appear under the inputs.
pub const AREA_ROWS: usize = 5;
pub const LABEL_FLASH: Duration = Duration::from_millis(700);

pub struct App {
    pub tab: Tab,
    pub mode: Mode,
    pub devices: Vec<Device>,
    pub cfg: Config,
    pub cfg_path: PathBuf,
    /// Set when the config file could not be parsed: saving is blocked so it is never overwritten.
    pub cfg_error: Option<String>,
    /// `None` = default profile.
    pub profile: Option<String>,
    /// One cursor over inputs first, then the area settings.
    pub sel: usize,
    pub inputs_state: TableState,
    pub area_state: TableState,
    pub list: ListState,
    pub pressed: HashSet<String>,
    pub flash: HashMap<String, Instant>,
    pub ring_raw: Option<i32>,
    pub last_turn: Option<(Turn, Instant)>,
    pub monitors: Vec<Monitor>,
    pub tablets: Vec<(String, f64, f64)>,
    pub hypr_ok: bool,
    pub daemon_running: bool,
    pub input_errors: Vec<String>,
    /// Selected card in the HotKey Palette.
    pub palette_sel: usize,
    /// Click targets recorded by the last draw: palette cards and the Install button.
    pub palette_hits: Vec<(Rect, usize)>,
    pub install_btn: Option<Rect>,
    /// Lowercase classes of the windows open now.
    pub open_classes: Vec<String>,
    pub status: Option<(String, Level, Instant)>,
    pub quit: bool,
    hub: Hub,
    ring: Ring,
    codes: BTreeSet<u16>,
}

impl App {
    pub fn new() -> App {
        let cfg_path = config::config_path();
        let (cfg, cfg_error) = match Config::load(&cfg_path) {
            Ok(c) => (c, None),
            Err(e) => (Config::default(), Some(e)),
        };
        let mut hub = Hub::new();
        let devices = hub.rescan();
        let ring = Ring::new(cfg.ring.step);
        let mut app = App {
            tab: Tab::Tablet,
            mode: Mode::Normal,
            devices,
            cfg,
            cfg_path,
            cfg_error,
            profile: None,
            sel: 0,
            inputs_state: TableState::default(),
            area_state: TableState::default(),
            list: ListState::default(),
            pressed: HashSet::new(),
            flash: HashMap::new(),
            ring_raw: None,
            last_turn: None,
            monitors: Vec::new(),
            tablets: Vec::new(),
            hypr_ok: false,
            daemon_running: false,
            input_errors: Vec::new(),
            palette_sel: 0,
            palette_hits: Vec::new(),
            install_btn: None,
            open_classes: Vec::new(),
            status: None,
            quit: false,
            hub,
            ring,
            codes: BTreeSet::new(),
        };
        app.refresh_codes();
        app.refresh_hypr();
        app.daemon_running = daemon_running();
        if let Some(e) = app.cfg_error.clone() {
            app.say(format!("config is broken, saving is disabled: {e}"), Level::Err);
        } else if app.has_pad() && app.cfg.layout.slots.is_empty() {
            app.say("press L once to teach where your keys are, so the drawing matches your tablet", Level::Info);
        }
        app
    }

    pub fn say(&mut self, msg: impl Into<String>, level: Level) {
        self.status = Some((msg.into(), level, Instant::now()));
    }

    // ---------- data ----------

    fn refresh_codes(&mut self) {
        for d in self.devices.iter().filter(|d| d.kind == Kind::Pad) {
            self.codes.extend(d.buttons.iter().copied());
        }
    }

    fn refresh_hypr(&mut self) {
        self.hypr_ok = hypr::available();
        if self.hypr_ok {
            self.monitors = hypr::monitors();
            self.tablets = hypr::tablet_sizes();
            self.open_classes = hypr::client_classes().iter().map(|c| c.to_lowercase()).collect();
        } else {
            self.monitors.clear();
            self.tablets.clear();
        }
    }

    pub fn has_pad(&self) -> bool {
        self.devices.iter().any(|d| d.kind == Kind::Pad)
    }

    pub fn has_ring(&self) -> bool {
        !self.has_pad() || self.devices.iter().any(|d| d.has_ring)
    }

    fn code_names(&self) -> Vec<String> {
        if self.codes.is_empty() {
            (0x100u16..0x108).map(device::button_name).collect()
        } else {
            self.codes.iter().map(|c| device::button_name(*c)).collect()
        }
    }

    /// Where the keys are drawn: (slots top to bottom, ring center button, taught by the user).
    /// Without teaching, libwacom's map for Intuos Pro: the first 8 buttons run top to bottom
    /// on the left edge, the 9th is the ring's center button.
    pub fn layout(&self) -> (Vec<String>, Option<String>, bool) {
        let all = self.code_names();
        let l = &self.cfg.layout;
        if !l.slots.is_empty() {
            let center = (!l.center.is_empty()).then(|| l.center.clone());
            return (l.slots.clone(), center, true);
        }
        if all.len() == 9 {
            (all[..8].to_vec(), Some(all[8].clone()), false)
        } else {
            (all, None, false)
        }
    }

    /// Inputs in the list: keys as drawn, the ring center, any extra button, then the ring turns.
    pub fn inputs(&self) -> Vec<String> {
        let (slots, center, _) = self.layout();
        let mut rows = slots;
        if let Some(c) = center {
            rows.push(c);
        }
        for n in self.code_names() {
            if !rows.contains(&n) {
                rows.push(n);
            }
        }
        if self.has_ring() {
            rows.push(RING_CW.into());
            rows.push(RING_CCW.into());
            rows.push(RING_SPEED.into());
        }
        rows
    }

    pub fn total_rows(&self) -> usize {
        self.inputs().len() + AREA_ROWS
    }

    /// The selected input, if the cursor is on one (not on an area setting).
    pub fn selected_input(&self) -> Option<String> {
        self.inputs().get(self.sel).cloned()
    }

    /// Index into the area settings if the cursor is on one.
    pub fn selected_area(&self) -> Option<usize> {
        self.sel.checked_sub(self.inputs().len()).filter(|i| *i < AREA_ROWS)
    }

    pub fn sync_states(&mut self) {
        let n = self.inputs().len();
        self.inputs_state.select((self.sel < n).then_some(self.sel));
        self.area_state.select(self.sel.checked_sub(n));
    }

    pub fn profiles(&self) -> Vec<Option<String>> {
        std::iter::once(None).chain(self.cfg.apps.keys().cloned().map(Some)).collect()
    }

    /// Action text for an input in the current profile, and whether it is inherited from the default one.
    pub fn action_text(&self, input: &str) -> (Option<String>, bool) {
        match &self.profile {
            None => (self.cfg.buttons.get(input).cloned(), false),
            Some(app) => match self.cfg.apps.get(app).and_then(|m| m.get(input)) {
                Some(t) => (Some(t.clone()), false),
                None => (self.cfg.buttons.get(input).cloned(), true),
            },
        }
    }

    pub fn area_tablet(&self) -> Option<&(String, f64, f64)> {
        self.tablets.first()
    }

    // ---------- device events ----------

    fn on_msg(&mut self, msg: Msg) {
        match msg {
            Msg::Event { ev } => self.on_event(ev),
            Msg::Gone(p) => {
                self.hub.forget(&p);
                self.say(format!("{} disconnected", p.display()), Level::Info);
            }
            Msg::Reload | Msg::Focus(_) | Msg::Window(_) => {}
            Msg::OpenFailed { path, error } => {
                let m = format!("cannot read {}: {error} (add your user to the `input` group)", path.display());
                if !self.input_errors.contains(&m) {
                    self.input_errors.push(m.clone());
                }
                self.say(m, Level::Err);
            }
        }
    }

    fn on_event(&mut self, ev: InputEvent) {
        match (ev.kind, ev.code) {
            (EV_KEY, code) if device::is_pad_button(code) && ev.value <= 1 => {
                let name = device::button_name(code);
                // a button the kernel did not announce still gets a row
                self.codes.insert(code);
                if ev.value == 1 {
                    self.pressed.insert(name.clone());
                    self.flash.insert(name.clone(), Instant::now());
                    if matches!(self.mode, Mode::Learn { .. }) {
                        self.learn_press(&name);
                    } else if self.tab == Tab::Tablet && matches!(self.mode, Mode::Normal) {
                        self.select_input(&name);
                    }
                } else {
                    self.pressed.remove(&name);
                }
            }
            (EV_ABS, device::ABS_WHEEL) => {
                self.ring_raw = Some(ev.value);
                if let Some((turn, _)) = self.ring.feed(ev.value) {
                    self.last_turn = Some((turn, Instant::now()));
                    let name = if turn == Turn::Clockwise { RING_CW } else { RING_CCW };
                    self.flash.insert(name.to_string(), Instant::now());
                    if self.tab == Tab::Tablet && matches!(self.mode, Mode::Normal) {
                        self.select_input(name);
                    }
                }
            }
            _ => {}
        }
    }

    fn select_input(&mut self, name: &str) {
        if let Some(i) = self.inputs().iter().position(|r| r == name) {
            self.sel = i;
        }
    }

    fn on_tick(&mut self) {
        let before = self.devices.clone();
        self.devices = self.hub.rescan();
        if before != self.devices {
            self.refresh_codes();
            let n = self.devices.iter().filter(|d| d.kind == Kind::Pad).count();
            self.say(format!("tablet devices changed ({n} pad)"), Level::Info);
            self.refresh_hypr();
        } else {
            self.refresh_hypr();
        }
        self.daemon_running = daemon_running();
        self.sel = self.sel.min(self.total_rows().saturating_sub(1));
    }

    // ---------- persistence ----------

    fn persist(&mut self) -> bool {
        if let Some(e) = &self.cfg_error {
            let m = format!("not saved, config file is broken (r reloads it): {e}");
            self.say(m, Level::Err);
            return false;
        }
        match self.cfg.save(&self.cfg_path) {
            Ok(()) => true,
            Err(e) => {
                self.say(format!("save failed: {e}"), Level::Err);
                false
            }
        }
    }

    fn reload(&mut self) {
        match Config::load(&self.cfg_path) {
            Ok(c) => {
                self.cfg = c;
                self.cfg_error = None;
                if let Some(p) = &self.profile {
                    if !self.cfg.apps.contains_key(p) {
                        self.profile = None;
                    }
                }
                self.sync_ring_preview();
                self.say("config reloaded from disk", Level::Ok);
            }
            Err(e) => {
                self.cfg_error = Some(e.clone());
                self.say(format!("config is broken: {e}"), Level::Err);
            }
        }
    }

    fn set_action(&mut self, input: &str, action: Option<&Action>) {
        let profile = self.profile.clone();
        self.cfg.set(profile.as_deref(), input, action);
        if self.persist() {
            let msg = match action {
                Some(a) => format!("{input} = {}  (saved, the daemon picks it up within 2s)", a.describe()),
                None => format!("{input} cleared"),
            };
            self.say(msg, Level::Ok);
        }
    }

    // ---------- keys ----------

    fn on_key(&mut self, key: KeyEvent) {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            self.quit = true;
            return;
        }
        match std::mem::replace(&mut self.mode, Mode::Normal) {
            Mode::Normal => self.key_normal(key),
            Mode::Edit { buf, cur } => self.key_edit(key, buf, cur),
            Mode::PickApp { items } => self.key_pick(key, items),
            Mode::TypeApp { buf } => self.key_type_app(key, buf),
            Mode::ConfirmRemoveApp => {
                if matches!(key.code, KeyCode::Char('y') | KeyCode::Char('Y')) {
                    if let Some(p) = self.profile.take() {
                        self.cfg.remove_app(&p);
                        if self.persist() {
                            self.say(format!("profile {p} removed"), Level::Ok);
                        }
                    }
                }
            }
            Mode::Learn { center, center_done, slots } => self.key_learn(key, center, center_done, slots),
        }
        self.sel = self.sel.min(self.total_rows().saturating_sub(1));
    }

    fn key_normal(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Char('q') | KeyCode::Esc => self.quit = true,
            KeyCode::Char('1') => self.tab = Tab::Tablet,
            KeyCode::Char('2') => self.tab = Tab::Devices,
            KeyCode::Char('3') | KeyCode::Char('p') | KeyCode::Char('P') => {
                self.tab = Tab::Palette;
                self.refresh_hypr();
            }
            KeyCode::Char('4') | KeyCode::Char('?') => self.tab = Tab::Help,
            KeyCode::Tab => self.goto_tab(1),
            KeyCode::BackTab => self.goto_tab(-1),
            _ if self.tab == Tab::Tablet => self.key_tablet(key),
            _ if self.tab == Tab::Palette => self.key_palette(key),
            _ => {}
        }
    }

    fn goto_tab(&mut self, d: isize) {
        let n = Tab::ALL.len() as isize;
        self.tab = Tab::ALL[(self.tab.index() as isize + d).rem_euclid(n) as usize];
        if self.tab != Tab::Help {
            self.refresh_hypr();
        }
    }

    fn key_tablet(&mut self, key: KeyEvent) {
        let last = self.total_rows().saturating_sub(1);
        match key.code {
            KeyCode::Down | KeyCode::Char('j') => self.sel = (self.sel + 1).min(last),
            KeyCode::Up | KeyCode::Char('k') => self.sel = self.sel.saturating_sub(1),
            KeyCode::Home | KeyCode::Char('g') => self.sel = 0,
            KeyCode::End | KeyCode::Char('G') => self.sel = last,
            KeyCode::Left | KeyCode::Char('h') => self.step(-1),
            KeyCode::Right | KeyCode::Char('l') => self.step(1),
            KeyCode::Enter | KeyCode::Char('e') | KeyCode::Char(' ') => self.activate(),
            KeyCode::Char('d') | KeyCode::Delete | KeyCode::Backspace => {
                if let Some(input) = self.selected_input() {
                    if input == RING_SPEED {
                        let profile = self.profile.clone();
                        self.cfg.set_ring_step(profile.as_deref(), None);
                        self.sync_ring_preview();
                        if self.persist() {
                            self.say("ring speed reset", Level::Ok);
                        }
                    } else {
                        self.set_action(&input, None);
                    }
                }
            }
            KeyCode::Char('n') => {
                let mut items: Vec<String> = hypr::client_classes();
                items.retain(|c| !self.cfg.apps.contains_key(&c.to_lowercase()));
                self.list.select(Some(0));
                self.mode = Mode::PickApp { items };
            }
            KeyCode::Char('x') => {
                if self.profile.is_some() {
                    self.mode = Mode::ConfirmRemoveApp;
                } else {
                    self.say("the default profile cannot be removed", Level::Info);
                }
            }
            KeyCode::Char('L') => self.start_learn(),
            KeyCode::Char('D') => self.start_daemon(),
            KeyCode::Char('a') => self.area_apply(true),
            KeyCode::Char('E') => self.area_export(),
            KeyCode::Char('R') => self.area_reset(),
            KeyCode::Char('r') => self.reload(),
            _ => {}
        }
    }

    /// Left/right: change the profile on an input row, the value on an area row.
    fn step(&mut self, d: i32) {
        if self.selected_input().as_deref() == Some(RING_SPEED) {
            // right = faster
            self.ring_speed(d, false);
        } else if let Some(i) = self.selected_area() {
            self.area_change(i, d);
        } else {
            self.cycle_profile(d as isize);
        }
    }

    /// Move the ring speed of the current profile along `RING_STEPS`; `wrap` goes back to slowest after fastest.
    fn ring_speed(&mut self, d: i32, wrap: bool) {
        let profile = self.profile.clone();
        let (cur, _) = self.cfg.ring_step(profile.as_deref());
        let i = RING_STEPS.iter().position(|s| *s == cur).unwrap_or(2) as i32;
        let n = RING_STEPS.len() as i32;
        let j = if wrap { (i + d).rem_euclid(n) } else { (i + d).clamp(0, n - 1) };
        self.cfg.set_ring_step(profile.as_deref(), Some(RING_STEPS[j as usize]));
        self.ring.set_step(RING_STEPS[j as usize]);
        if self.persist() {
            self.say(format!("ring speed: {} presses per turn (saved, the daemon picks it up within 2s)", 72 / RING_STEPS[j as usize]), Level::Ok);
        }
    }

    /// Enter: edit an input, or flip/advance an area setting.
    fn activate(&mut self) {
        if self.selected_input().as_deref() == Some(RING_SPEED) {
            self.ring_speed(1, true);
        } else if let Some(i) = self.selected_area() {
            self.area_change(i, 1);
        } else if let Some(input) = self.selected_input() {
            let (text, _) = self.action_text(&input);
            let buf = text.unwrap_or_default();
            let cur = buf.chars().count();
            self.mode = Mode::Edit { buf, cur };
        }
    }

    /// The live ring preview uses the speed of the profile being edited.
    fn sync_ring_preview(&mut self) {
        let (step, _) = self.cfg.ring_step(self.profile.as_deref());
        self.ring.set_step(step);
    }

    /// Which profile a preset goes to, and whether that app is open now. `None` = the default profile.
    pub fn preset_target(&self, p: &presets::Preset) -> (Option<String>, bool) {
        if p.classes.is_empty() {
            return (self.profile.clone(), true);
        }
        match p.classes.iter().find(|c| self.open_classes.iter().any(|o| o == **c)) {
            Some(c) => (Some((*c).to_string()), true),
            None => (Some(p.classes[0].to_string()), false),
        }
    }

    /// How much of a preset is already in its profile: (inputs that match, inputs the preset sets).
    pub fn preset_status(&self, p: &presets::Preset) -> (usize, usize) {
        let (target, _) = self.preset_target(p);
        let own = match target.as_deref() {
            None => Some(&self.cfg.buttons),
            Some(a) => self.cfg.apps.get(a),
        };
        let (slots, _, _) = self.layout();
        let mut wanted: Vec<(String, &str)> = p.keys.iter().enumerate().filter_map(|(i, t)| slots.get(i).map(|s| (s.clone(), *t))).filter(|(_, t)| !t.is_empty()).collect();
        wanted.push((RING_CW.into(), p.ring_cw));
        wanted.push((RING_CCW.into(), p.ring_ccw));
        let total = wanted.len();
        let matched = wanted
            .iter()
            .filter(|(input, text)| {
                let want = Action::parse(text).map(|a| a.to_string());
                own.and_then(|m| m.get(input)).is_some_and(|have| Action::parse(have).map(|a| a.to_string()) == want)
            })
            .count();
        (matched, total)
    }

    fn key_palette(&mut self, key: KeyEvent) {
        let last = presets::ALL.len() - 1;
        match key.code {
            KeyCode::Down | KeyCode::Char('j') => self.palette_sel = (self.palette_sel + 1).min(last),
            KeyCode::Up | KeyCode::Char('k') => self.palette_sel = self.palette_sel.saturating_sub(1),
            KeyCode::Home | KeyCode::Char('g') => self.palette_sel = 0,
            KeyCode::End | KeyCode::Char('G') => self.palette_sel = last,
            KeyCode::Enter | KeyCode::Char('i') | KeyCode::Char(' ') => self.apply_preset(self.palette_sel),
            _ => {}
        }
    }

    /// Left click on a palette card selects it; a click on the Install button installs the set.
    pub fn on_mouse(&mut self, m: MouseEvent) {
        if !matches!(m.kind, MouseEventKind::Down(MouseButton::Left)) || self.tab != Tab::Palette || !matches!(self.mode, Mode::Normal) {
            return;
        }
        let inside = |r: &Rect| m.column >= r.x && m.column < r.x + r.width && m.row >= r.y && m.row < r.y + r.height;
        if let Some(r) = self.install_btn {
            if inside(&r) {
                self.apply_preset(self.palette_sel);
                return;
            }
        }
        if let Some((_, i)) = self.palette_hits.iter().find(|(r, _)| inside(r)) {
            self.palette_sel = *i;
        }
    }

    /// Fill a profile from a preset. Only empty inputs are filled: nothing you set is overwritten.
    /// A preset for specific apps goes to a profile of that app (the one open now, else the first class).
    fn apply_preset(&mut self, idx: usize) {
        let Some(p) = presets::ALL.get(idx) else { return };
        let target: Option<String> = match self.preset_target(p) {
            (Some(class), _) if !p.classes.is_empty() => Some(self.cfg.add_app(&class)),
            (t, _) => t,
        };
        let (slots, _, _) = self.layout();
        let mut added = 0;
        let mut put = |cfg: &mut Config, input: &str, text: &str| {
            let own = match target.as_deref() {
                None => cfg.buttons.contains_key(input),
                Some(a) => cfg.apps.get(a).is_some_and(|m| m.contains_key(input)),
            };
            if !own && !text.is_empty() {
                if let Ok(a) = Action::parse(text) {
                    cfg.set(target.as_deref(), input, Some(&a));
                    added += 1;
                }
            }
        };
        for (i, text) in p.keys.iter().enumerate() {
            if let Some(input) = slots.get(i) {
                put(&mut self.cfg, input, text);
            }
        }
        put(&mut self.cfg, RING_CW, p.ring_cw);
        put(&mut self.cfg, RING_CCW, p.ring_ccw);
        if let (Some(app), Some(step)) = (target.as_deref(), p.ring_step) {
            if !self.cfg.ring.apps.contains_key(app) {
                self.cfg.set_ring_step(Some(app), Some(step));
            }
        }
        self.profile = target.clone();
        self.sync_ring_preview();
        let name = target.unwrap_or_else(|| "default".into());
        if added == 0 {
            self.say(format!("{}: nothing to add, every input of profile {name} is already set", p.title), Level::Info);
        } else if self.persist() {
            self.say(format!("{}: {added} inputs filled in profile {name}. Check them against your app's own shortcuts", p.title), Level::Ok);
        }
    }

    fn cycle_profile(&mut self, d: isize) {
        let list = self.profiles();
        let i = list.iter().position(|p| *p == self.profile).unwrap_or(0) as isize;
        let j = (i + d).rem_euclid(list.len() as isize) as usize;
        self.profile = list[j].clone();
        self.sync_ring_preview();
    }

    fn key_edit(&mut self, key: KeyEvent, mut buf: String, mut cur: usize) {
        let len = buf.chars().count();
        let byte = |s: &str, c: usize| s.char_indices().nth(c).map(|(i, _)| i).unwrap_or(s.len());
        match key.code {
            KeyCode::Esc => return,
            KeyCode::Enter => {
                let Some(input) = self.selected_input() else { return };
                if buf.trim().is_empty() {
                    self.set_action(&input, None);
                    return;
                }
                match Action::parse(&buf) {
                    Ok(a) => self.set_action(&input, Some(&a)),
                    Err(e) => {
                        self.say(format!("not saved: {e}"), Level::Err);
                        self.mode = Mode::Edit { buf, cur };
                    }
                }
                return;
            }
            KeyCode::Left => cur = cur.saturating_sub(1),
            KeyCode::Right => cur = (cur + 1).min(len),
            KeyCode::Home => cur = 0,
            KeyCode::End => cur = len,
            KeyCode::Backspace => {
                if cur > 0 {
                    let b = byte(&buf, cur - 1);
                    buf.remove(b);
                    cur -= 1;
                }
            }
            KeyCode::Delete => {
                if cur < len {
                    let b = byte(&buf, cur);
                    buf.remove(b);
                }
            }
            KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                buf.clear();
                cur = 0;
            }
            KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) && !c.is_control() => {
                let b = byte(&buf, cur);
                buf.insert(b, c);
                cur += 1;
            }
            _ => {}
        }
        self.mode = Mode::Edit { buf, cur };
    }

    fn key_pick(&mut self, key: KeyEvent, items: Vec<String>) {
        // the last row of the list is "type it by hand"
        let total = items.len() + 1;
        let cur = self.list.selected().unwrap_or(0);
        match key.code {
            KeyCode::Esc => return,
            KeyCode::Down | KeyCode::Char('j') => self.list.select(Some((cur + 1).min(total - 1))),
            KeyCode::Up | KeyCode::Char('k') => self.list.select(Some(cur.saturating_sub(1))),
            KeyCode::Enter => {
                if cur < items.len() {
                    self.add_app(&items[cur]);
                } else {
                    self.mode = Mode::TypeApp { buf: String::new() };
                }
                return;
            }
            _ => {}
        }
        self.mode = Mode::PickApp { items };
    }

    fn key_type_app(&mut self, key: KeyEvent, mut buf: String) {
        match key.code {
            KeyCode::Esc => return,
            KeyCode::Enter => {
                if !buf.trim().is_empty() {
                    self.add_app(&buf);
                }
                return;
            }
            KeyCode::Backspace => {
                buf.pop();
            }
            KeyCode::Char(c) if !c.is_control() && !key.modifiers.contains(KeyModifiers::CONTROL) => buf.push(c),
            _ => {}
        }
        self.mode = Mode::TypeApp { buf };
    }

    fn add_app(&mut self, class: &str) {
        let key = self.cfg.add_app(class);
        if self.persist() {
            self.say(format!("profile {key}: set only what differs, the rest comes from the default profile"), Level::Ok);
        }
        self.profile = Some(key);
    }

    // ---------- daemon ----------

    /// Start `wacom-tui daemon` detached (its own session, so closing this terminal does not stop it).
    fn start_daemon(&mut self) {
        if daemon_running() {
            self.say("the daemon is already running", Level::Info);
            return;
        }
        let exe = match std::env::current_exe() {
            Ok(p) => p,
            Err(e) => return self.say(format!("cannot find my own path: {e}"), Level::Err),
        };
        let started = std::process::Command::new("setsid")
            .arg("-f")
            .arg(exe)
            .arg("daemon")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
        match started {
            Ok(s) if s.success() => {
                std::thread::sleep(Duration::from_millis(300));
                self.daemon_running = daemon_running();
                if self.daemon_running {
                    self.say("daemon started; add `exec-once = wacom-tui daemon` to Hyprland to start it at login", Level::Ok);
                } else {
                    self.say("daemon did not stay up, run `wacom-tui daemon -v` in a terminal to see why", Level::Err);
                }
            }
            Ok(s) => self.say(format!("could not start the daemon ({s})"), Level::Err),
            Err(e) => self.say(format!("could not start the daemon: {e}"), Level::Err),
        }
    }

    // ---------- teaching the layout ----------

    fn start_learn(&mut self) {
        if !self.has_pad() {
            self.say("no pad found, plug the tablet in first", Level::Err);
            return;
        }
        self.mode = Mode::Learn { center: None, center_done: false, slots: Vec::new() };
    }

    /// Keyboard while teaching: Enter = "this tablet has no ring button", Esc = cancel.
    fn key_learn(&mut self, key: KeyEvent, center: Option<String>, center_done: bool, slots: Vec<String>) {
        match key.code {
            KeyCode::Esc => {}
            KeyCode::Enter if !center_done => {
                self.mode = Mode::Learn { center: None, center_done: true, slots };
                self.learn_check();
            }
            _ => self.mode = Mode::Learn { center, center_done, slots },
        }
    }

    fn learn_press(&mut self, name: &str) {
        let Mode::Learn { center, center_done, slots } = &mut self.mode else { return };
        if !*center_done {
            *center = Some(name.to_string());
            *center_done = true;
        } else if center.as_deref() != Some(name) && !slots.iter().any(|s| s == name) {
            slots.push(name.to_string());
        }
        self.learn_check();
    }

    /// Finish when every known button has a place.
    fn learn_check(&mut self) {
        let total = self.code_names().len();
        let Mode::Learn { center, center_done, slots } = &self.mode else { return };
        if !*center_done || slots.len() + usize::from(center.is_some()) < total {
            return;
        }
        self.cfg.layout.slots = slots.clone();
        self.cfg.layout.center = center.clone().unwrap_or_default();
        self.mode = Mode::Normal;
        if self.persist() {
            self.say("layout saved, the drawing now matches your tablet", Level::Ok);
        }
    }

    // ---------- area ----------

    fn area_change(&mut self, row: usize, d: i32) {
        let t = &mut self.cfg.tablet;
        match row {
            0 => {
                // "" (all monitors), "@active" (follows focus), then every connected monitor
                let mut names: Vec<String> = vec![String::new(), config::OUTPUT_ACTIVE.to_string()];
                names.extend(self.monitors.iter().map(|m| m.name.clone()));
                let i = names.iter().position(|n| *n == t.output).unwrap_or(0) as i32;
                t.output = names[(i + d).rem_euclid(names.len() as i32) as usize].clone();
            }
            1 => t.keep_aspect = !t.keep_aspect,
            2 => t.area_percent = (t.area_percent as i32 + 5 * d).clamp(20, 100) as u32,
            3 => t.left_handed = !t.left_handed,
            _ => t.relative = !t.relative,
        }
        // a live (managed) tablet follows every change at once
        if self.cfg.tablet.manage {
            self.area_apply(false);
        } else if self.persist() {
            self.say("saved, press a to apply it to the tablet", Level::Info);
        }
    }

    fn area_apply(&mut self, take_control: bool) {
        if take_control {
            self.cfg.tablet.manage = true;
        }
        match tablet::apply(&self.cfg.tablet) {
            Ok(n) => {
                if self.persist() {
                    self.say(format!("applied to {n} tablet(s); the daemon keeps it applied after reloads and replug"), Level::Ok);
                }
            }
            Err(e) => {
                self.persist();
                self.say(format!("not applied: {e}"), Level::Err);
            }
        }
    }

    fn area_reset(&mut self) {
        self.cfg.tablet = config::TabletCfg::default();
        match tablet::apply(&self.cfg.tablet) {
            Ok(_) => self.say("tablet settings reset, wacom-tui no longer manages them", Level::Ok),
            Err(e) => self.say(format!("reset saved, live reset failed: {e}"), Level::Err),
        }
        self.persist();
    }

    fn area_export(&mut self) {
        let Some((name, w, h)) = self.area_tablet().cloned() else {
            self.say("Hyprland sees no tablet", Level::Err);
            return;
        };
        let (opts, _) = tablet::plan(&self.cfg.tablet, w, h, &self.monitors);
        let text = tablet::snippet(&name, &opts);
        let path = self.cfg_path.with_file_name("hyprland-tablet.conf");
        match fs::write(&path, text) {
            Ok(()) => self.say(format!("written {}, add to hyprland.conf: source = {}", path.display(), path.display()), Level::Ok),
            Err(e) => self.say(format!("export failed: {e}"), Level::Err),
        }
    }
}

/// Is `wacom-tui daemon` running? (look through /proc, no extra tools)
pub fn daemon_running() -> bool {
    let me = std::process::id().to_string();
    let Ok(dir) = fs::read_dir("/proc") else { return false };
    for e in dir.flatten() {
        let name = e.file_name();
        let Some(pid) = name.to_str() else { continue };
        if pid.is_empty() || !pid.bytes().all(|b| b.is_ascii_digit()) || pid == me {
            continue;
        }
        let Ok(raw) = fs::read(e.path().join("cmdline")) else { continue };
        let mut args = raw.split(|b| *b == 0);
        let (Some(exe), Some(sub)) = (args.next(), args.next()) else { continue };
        if exe.ends_with(b"wacom-tui") && sub == b"daemon" {
            return true;
        }
    }
    false
}

pub fn run() -> Result<(), String> {
    let mut app = App::new();
    let mut terminal = ratatui::init();
    // mouse clicks (HotKey Palette); switched off again on exit and on panic
    let _ = execute!(std::io::stdout(), EnableMouseCapture);
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = execute!(std::io::stdout(), DisableMouseCapture);
        hook(info);
    }));
    let res = event_loop(&mut app, &mut terminal);
    let _ = execute!(std::io::stdout(), DisableMouseCapture);
    ratatui::restore();
    res.map_err(|e| e.to_string())
}

fn event_loop(app: &mut App, terminal: &mut DefaultTerminal) -> std::io::Result<()> {
    let mut dirty = true;
    let mut last_tick = Instant::now();
    while !app.quit {
        if dirty {
            app.sync_states();
            terminal.draw(|f| ui::draw(f, app))?;
            dirty = false;
        }
        if event::poll(Duration::from_millis(50))? {
            loop {
                match event::read()? {
                    Event::Key(k) if k.kind == KeyEventKind::Press => app.on_key(k),
                    Event::Mouse(m) => app.on_mouse(m),
                    _ => {}
                }
                dirty = true;
                if !event::poll(Duration::ZERO)? {
                    break;
                }
            }
        }
        while let Ok(msg) = app.hub.rx.try_recv() {
            app.on_msg(msg);
            dirty = true;
        }
        if last_tick.elapsed() >= Duration::from_secs(2) {
            last_tick = Instant::now();
            app.on_tick();
            dirty = true;
        }
        // expire flashes and old status lines
        let before = (app.flash.len(), app.status.is_some(), app.last_turn.is_some());
        app.flash.retain(|_, t| t.elapsed() < LABEL_FLASH);
        if app.status.as_ref().is_some_and(|(_, _, t)| t.elapsed() > Duration::from_secs(8)) {
            app.status = None;
        }
        if app.last_turn.is_some_and(|(_, t)| t.elapsed() > LABEL_FLASH) {
            app.last_turn = None;
        }
        if before != (app.flash.len(), app.status.is_some(), app.last_turn.is_some()) {
            dirty = true;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_layout_follows_libwacom_for_nine_buttons() {
        let mut app = App::new();
        app.cfg.layout = Default::default();
        app.codes = (0x100u16..=0x108).collect();
        let (slots, center, taught) = app.layout();
        assert_eq!(slots, (0..8).map(|i| format!("BTN_{i}")).collect::<Vec<_>>());
        assert_eq!(center.as_deref(), Some("BTN_8"));
        assert!(!taught);
    }

    #[test]
    fn ring_speed_row_changes_per_profile() {
        let mut app = App::new();
        app.cfg_error = Some("no saving in tests".into()); // keeps the real config file untouched
        app.cfg = Config::default();
        app.profile = Some("brave-browser".into());
        app.cfg.add_app("brave-browser");
        app.ring_speed(1, false); // 6 -> 4 (faster)
        assert_eq!(app.cfg.ring_step(Some("brave-browser")), (4, false));
        assert_eq!(app.cfg.ring_step(None), (6, false));
        for _ in 0..10 {
            app.ring_speed(1, false);
        }
        assert_eq!(app.cfg.ring_step(Some("brave-browser")).0, 1); // stops at the fastest
        app.ring_speed(1, true);
        assert_eq!(app.cfg.ring_step(Some("brave-browser")).0, 12); // wraps to the slowest
        assert!(app.inputs().contains(&RING_SPEED.to_string()) == app.has_ring());
    }

    #[test]
    fn preset_fills_only_empty_inputs_in_an_app_profile() {
        let mut app = App::new();
        app.cfg_error = Some("no saving in tests".into());
        app.cfg = Config::default();
        app.codes = (0x100u16..=0x108).collect();
        // an existing mapping must survive
        app.cfg.add_app("krita");
        app.cfg.set(Some("krita"), "BTN_0", Some(&Action::parse("alt+1").unwrap()));
        let idx = presets::ALL.iter().position(|p| p.title == "Krita").unwrap();
        app.apply_preset(idx);
        assert_eq!(app.profile.as_deref(), Some("krita"));
        let m = &app.cfg.apps["krita"];
        assert_eq!(m["BTN_0"], "alt+1"); // kept
        assert_eq!(m["BTN_1"], "ctrl+shift+z"); // filled
        assert_eq!(m[RING_CW], "bracketright");
        assert_eq!(app.cfg.ring_step(Some("krita")), (6, false));
        assert!(app.cfg.buttons.is_empty()); // the default profile is untouched
    }

    #[test]
    fn preset_without_classes_fills_the_current_profile() {
        let mut app = App::new();
        app.cfg_error = Some("no saving in tests".into());
        app.cfg = Config::default();
        app.codes = (0x100u16..=0x108).collect();
        app.profile = None;
        app.apply_preset(0);
        assert_eq!(app.cfg.buttons["BTN_0"], "ctrl+z");
        assert_eq!(app.cfg.buttons["BTN_7"], "ctrl+0");
    }

    #[test]
    fn taught_layout_wins() {
        let mut app = App::new();
        app.codes = (0x100u16..=0x108).collect();
        app.cfg.layout.slots = vec!["BTN_3".into(), "BTN_1".into()];
        app.cfg.layout.center = "BTN_0".into();
        let (slots, center, taught) = app.layout();
        assert_eq!(slots, vec!["BTN_3", "BTN_1"]);
        assert_eq!(center.as_deref(), Some("BTN_0"));
        assert!(taught);
        // every known button still gets a row, taught or not
        assert!(app.inputs().contains(&"BTN_8".to_string()));
    }
}
