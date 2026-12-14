//! Ready-made key sets for common programs. Starting points, not gospel: they follow general advice
//! (group related tools, undo/redo close at hand, brush size and zoom on the ring) and each program's
//! default shortcuts, so check them against your own keymap.
//!
//! Keys are listed top to bottom and go to the physical slots of the tablet's layout.

pub struct Preset {
    pub title: &'static str,
    pub note: &'static str,
    /// Window classes this set is for. Empty = the profile you are editing (any app).
    pub classes: &'static [&'static str],
    /// Up to 8 keys, top to bottom. Empty string = leave that key alone.
    pub keys: [&'static str; 8],
    pub ring_cw: &'static str,
    pub ring_ccw: &'static str,
    /// Ring positions per press (lower = faster). None = keep the profile's speed.
    pub ring_step: Option<u32>,
}

pub const ALL: [Preset; 7] = [
    Preset {
        title: "Drawing basics",
        note: "any app: undo, redo, brush, eraser, hand, zoom; ring = brush size",
        classes: &[],
        keys: ["ctrl+z", "ctrl+shift+z", "b", "e", "space", "ctrl+minus", "ctrl+equal", "ctrl+0"],
        ring_cw: "bracketright",
        ring_ccw: "bracketleft",
        ring_step: None,
    },
    Preset {
        title: "Krita",
        note: "brush and eraser together, mirror canvas, save; ring = brush size",
        classes: &["krita"],
        keys: ["ctrl+z", "ctrl+shift+z", "b", "e", "m", "5", "ctrl+minus", "ctrl+s"],
        ring_cw: "bracketright",
        ring_ccw: "bracketleft",
        ring_step: Some(6),
    },
    Preset {
        title: "GIMP",
        note: "paintbrush, eraser, swap colors, fit image; ring = brush size",
        classes: &["gimp", "gimp-2.10"],
        keys: ["ctrl+z", "ctrl+y", "p", "shift+e", "x", "ctrl+shift+j", "minus", "equal"],
        ring_cw: "bracketright",
        ring_ccw: "bracketleft",
        ring_step: Some(6),
    },
    Preset {
        title: "Inkscape",
        note: "selector, node, pen, fit page, duplicate; ring = zoom",
        classes: &["inkscape", "org.inkscape.inkscape"],
        keys: ["ctrl+z", "ctrl+shift+z", "s", "n", "b", "5", "ctrl+d", "ctrl+s"],
        ring_cw: "equal",
        ring_ccw: "minus",
        ring_step: Some(8),
    },
    Preset {
        title: "Blender",
        note: "edit mode, grab / rotate / scale, frame selected; ring = zoom",
        classes: &["blender"],
        keys: ["ctrl+z", "ctrl+shift+z", "Tab", "g", "r", "s", "x", "KP_Decimal"],
        ring_cw: "KP_Add",
        ring_ccw: "KP_Subtract",
        ring_step: Some(8),
    },
    Preset {
        title: "Browser: read and scroll",
        note: "back, forward, tabs, reload; ring = fast scroll",
        classes: &["brave-browser", "firefox", "chromium", "google-chrome", "zen"],
        keys: ["alt+Left", "alt+Right", "ctrl+t", "ctrl+w", "ctrl+shift+t", "F5", "ctrl+Prior", "ctrl+Next"],
        ring_cw: "Down",
        ring_ccw: "Up",
        ring_step: Some(2),
    },
    Preset {
        title: "Video editing (J K L)",
        note: "shuttle, play, mark in and out; ring = step frame by frame",
        classes: &["kdenlive", "org.kde.kdenlive"],
        keys: ["ctrl+z", "ctrl+shift+z", "j", "k", "l", "space", "i", "o"],
        ring_cw: "Right",
        ring_ccw: "Left",
        ring_step: Some(3),
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::action::Action;

    #[test]
    fn every_action_in_every_preset_is_valid() {
        for p in &ALL {
            for k in p.keys.iter().filter(|k| !k.is_empty()) {
                Action::parse(k).unwrap_or_else(|e| panic!("{}: {k}: {e}", p.title));
            }
            Action::parse(p.ring_cw).unwrap_or_else(|e| panic!("{} ring: {e}", p.title));
            Action::parse(p.ring_ccw).unwrap_or_else(|e| panic!("{} ring: {e}", p.title));
            if let Some(s) = p.ring_step {
                assert!(crate::config::RING_STEPS.contains(&s), "{}: step {s}", p.title);
            }
        }
    }

    #[test]
    fn classes_are_lowercase() {
        for p in &ALL {
            for c in p.classes {
                assert_eq!(*c, c.to_lowercase(), "{}", p.title);
            }
        }
    }
}
