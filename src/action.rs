//! What a tablet button does: send a keyboard shortcut or run a shell command.
//!
//! Text form (what the user types and what is stored in the config):
//!   `ctrl+shift+z`        a shortcut, sent to the focused window through Hyprland
//!   `!notify-send hello`  a shell command (everything after the `!`)

use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Modifier {
    Ctrl,
    Shift,
    Alt,
    Super,
}

impl Modifier {
    const ALL: [Modifier; 4] = [Modifier::Ctrl, Modifier::Shift, Modifier::Alt, Modifier::Super];

    fn parse(s: &str) -> Option<Modifier> {
        match s.to_ascii_lowercase().as_str() {
            "ctrl" | "control" | "ctl" => Some(Modifier::Ctrl),
            "shift" => Some(Modifier::Shift),
            "alt" | "option" => Some(Modifier::Alt),
            "super" | "meta" | "win" | "mod" | "cmd" => Some(Modifier::Super),
            _ => None,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Modifier::Ctrl => "ctrl",
            Modifier::Shift => "shift",
            Modifier::Alt => "alt",
            Modifier::Super => "super",
        }
    }

    fn hypr(self) -> &'static str {
        match self {
            Modifier::Ctrl => "CTRL",
            Modifier::Shift => "SHIFT",
            Modifier::Alt => "ALT",
            Modifier::Super => "SUPER",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shortcut {
    mods: Vec<Modifier>,
    /// xkb key name, e.g. `z`, `bracketleft`, `Return`, `F5`.
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Shortcut(Shortcut),
    Command(String),
}

/// xkb names for keys people type as punctuation or short aliases.
fn canonical_key(raw: &str) -> Result<String, String> {
    let lower = raw.to_ascii_lowercase();
    let named = match lower.as_str() {
        "[" => "bracketleft",
        "]" => "bracketright",
        "-" | "dash" => "minus",
        "=" => "equal",
        "," => "comma",
        "." => "period",
        "/" => "slash",
        "\\" => "backslash",
        ";" => "semicolon",
        "'" => "apostrophe",
        "`" => "grave",
        "enter" | "return" => "Return",
        "esc" | "escape" => "Escape",
        "tab" => "Tab",
        "space" | "spacebar" => "space",
        "backspace" | "bksp" => "BackSpace",
        "del" | "delete" => "Delete",
        "ins" | "insert" => "Insert",
        "up" => "Up",
        "down" => "Down",
        "left" => "Left",
        "right" => "Right",
        "home" => "Home",
        "end" => "End",
        "pageup" | "pgup" | "prior" => "Prior",
        "pagedown" | "pgdn" | "pgdown" | "next" => "Next",
        "plus" => "plus",
        _ => "",
    };
    if !named.is_empty() {
        return Ok(named.to_string());
    }
    // F1..F24
    if let Some(n) = lower.strip_prefix('f').and_then(|n| n.parse::<u8>().ok()) {
        if (1..=24).contains(&n) {
            return Ok(format!("F{n}"));
        }
    }
    let mut chars = raw.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        if c.is_ascii_alphabetic() {
            return Ok(c.to_ascii_lowercase().to_string());
        }
        if c.is_ascii_digit() {
            return Ok(c.to_string());
        }
    }
    // Any other xkb keysym name (e.g. `XF86AudioMute`): letters, digits, underscore only.
    if !raw.is_empty() && raw.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Ok(raw.to_string());
    }
    Err(format!("unknown key `{raw}`"))
}

impl Action {
    pub fn parse(input: &str) -> Result<Action, String> {
        let s = input.trim();
        if s.is_empty() {
            return Err("empty".into());
        }
        if let Some(cmd) = s.strip_prefix('!') {
            let cmd = cmd.trim();
            if cmd.is_empty() {
                return Err("command after `!` is empty".into());
            }
            if cmd.contains('\0') {
                return Err("command contains a NUL byte".into());
            }
            return Ok(Action::Command(cmd.to_string()));
        }

        // `ctrl++` and a lone `+` mean the plus key.
        let (head, key_raw) = if s == "+" {
            ("", "plus")
        } else if let Some(h) = s.strip_suffix("++") {
            (h, "plus")
        } else {
            match s.rsplit_once('+') {
                Some((h, k)) => (h, k.trim()),
                None => ("", s),
            }
        };
        let mut mods = Vec::new();
        if !head.trim().is_empty() {
            for part in head.split('+') {
                let part = part.trim();
                let m = Modifier::parse(part).ok_or_else(|| format!("unknown modifier `{part}`"))?;
                if !mods.contains(&m) {
                    mods.push(m);
                }
            }
        }
        mods.sort();
        let key = canonical_key(key_raw)?;
        Ok(Action::Shortcut(Shortcut { mods, key }))
    }

    /// Arguments for Hyprland's `sendshortcut` dispatcher.
    pub fn hypr_shortcut_args(&self) -> Option<String> {
        match self {
            Action::Shortcut(s) => {
                let mods: Vec<&str> = s.mods.iter().map(|m| m.hypr()).collect();
                Some(format!("{},{},activewindow", mods.join(" "), s.key))
            }
            Action::Command(_) => None,
        }
    }

    /// Short label for tables.
    pub fn describe(&self) -> String {
        match self {
            Action::Shortcut(_) => self.to_string(),
            Action::Command(c) => format!("run: {c}"),
        }
    }
}

impl fmt::Display for Action {
    /// Round-trips through [`Action::parse`].
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Action::Command(c) => write!(f, "!{c}"),
            Action::Shortcut(s) => {
                for m in Modifier::ALL.iter().filter(|m| s.mods.contains(m)) {
                    write!(f, "{}+", m.label())?;
                }
                if s.key == "plus" {
                    // keep the text form unambiguous
                    write!(f, "plus")
                } else {
                    write!(f, "{}", s.key)
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sc(s: &str) -> Action {
        Action::parse(s).unwrap_or_else(|e| panic!("{s}: {e}"))
    }

    #[test]
    fn parses_plain_and_modified_shortcuts() {
        assert_eq!(sc("z").to_string(), "z");
        assert_eq!(sc("Ctrl+Z").to_string(), "ctrl+z");
        assert_eq!(sc("shift+ctrl+z").to_string(), "ctrl+shift+z");
        assert_eq!(sc("ctrl+shift+ctrl+z").to_string(), "ctrl+shift+z");
    }

    #[test]
    fn punctuation_and_aliases() {
        assert_eq!(sc("[").to_string(), "bracketleft");
        assert_eq!(sc("ctrl+]").to_string(), "ctrl+bracketright");
        assert_eq!(sc("ctrl+-").to_string(), "ctrl+minus");
        assert_eq!(sc("ctrl+enter").to_string(), "ctrl+Return");
        assert_eq!(sc("pgup").to_string(), "Prior");
        assert_eq!(sc("f5").to_string(), "F5");
        assert_eq!(sc("XF86AudioMute").to_string(), "XF86AudioMute");
    }

    #[test]
    fn plus_key() {
        assert_eq!(sc("+").to_string(), "plus");
        assert_eq!(sc("ctrl++").to_string(), "ctrl+plus");
        assert_eq!(sc("ctrl+plus").to_string(), "ctrl+plus");
    }

    #[test]
    fn commands() {
        assert_eq!(sc("!notify-send hi").to_string(), "!notify-send hi");
        assert_eq!(sc("!  ls  ").describe(), "run: ls");
        assert!(Action::parse("!").is_err());
        assert!(Action::parse("!   ").is_err());
    }

    #[test]
    fn rejects_garbage() {
        assert!(Action::parse("").is_err());
        assert!(Action::parse("   ").is_err());
        assert!(Action::parse("hyper+z").is_err());
        assert!(Action::parse("ctrl+").is_err());
        assert!(Action::parse("ctrl+a b").is_err());
        assert!(Action::parse("ctrl+a,b").is_err());
    }

    #[test]
    fn round_trips() {
        for s in ["ctrl+z", "ctrl+shift+z", "super+alt+F5", "bracketleft", "!echo a+b", "ctrl+plus", "Return"] {
            let a = sc(s);
            assert_eq!(sc(&a.to_string()), a, "{s}");
        }
    }

    #[test]
    fn hyprland_args() {
        assert_eq!(sc("ctrl+shift+z").hypr_shortcut_args().unwrap(), "CTRL SHIFT,z,activewindow");
        assert_eq!(sc("e").hypr_shortcut_args().unwrap(), ",e,activewindow");
        assert_eq!(sc("!x").hypr_shortcut_args(), None);
    }
}
