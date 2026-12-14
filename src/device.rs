//! Find graphics tablets by reading `/proc/bus/input/devices` (no root, no extra tools).

use std::fs;
use std::path::PathBuf;

// evdev codes we care about
pub const BTN_0: u16 = 0x100;
pub const BTN_TOOL_PEN: u16 = 0x140;
pub const BTN_TOOL_FINGER: u16 = 0x145;
pub const BTN_TOUCH: u16 = 0x14a;
pub const ABS_RX: u16 = 0x03;
pub const ABS_RY: u16 = 0x04;
pub const ABS_WHEEL: u16 = 0x08;

/// USB vendor ids of the common tablet makers: Wacom, Huion, XP-Pen, UC-Logic (Gaomon, Veikk, ...).
const TABLET_VENDORS: [u16; 4] = [0x056a, 0x256c, 0x28bd, 0x5543];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Pen,
    Pad,
    Touch,
    Other,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Pen => "pen",
            Kind::Pad => "pad (buttons)",
            Kind::Touch => "touch",
            Kind::Other => "other",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    pub name: String,
    pub vendor: u16,
    pub product: u16,
    pub kind: Kind,
    pub event: Option<PathBuf>,
    /// Button codes the pad reports (BTN_0.. and friends), ascending.
    pub buttons: Vec<u16>,
    pub has_ring: bool,
    pub has_strip: bool,
}

impl Device {
    /// Model name without the `Pen` / `Pad` / `Finger` suffix the kernel adds.
    pub fn model(&self) -> &str {
        for suffix in [" Pen", " Pad", " Finger", " Touch", " Stylus", " Eraser", " Cursor"] {
            if let Some(m) = self.name.strip_suffix(suffix) {
                return m;
            }
        }
        &self.name
    }
}

/// Kernel bitmaps are printed as hex words, most significant word first.
/// Returns words with index 0 = lowest 64 bits.
pub fn parse_bitmap(s: &str) -> Vec<u64> {
    let mut words: Vec<u64> = s
        .split_whitespace()
        .map(|w| u64::from_str_radix(w, 16).unwrap_or(0))
        .collect();
    words.reverse();
    words
}

pub fn has_bit(words: &[u64], bit: u16) -> bool {
    let (w, b) = ((bit / 64) as usize, bit % 64);
    words.get(w).is_some_and(|v| v >> b & 1 == 1)
}

/// Human name of a pad button code, matching the kernel / libinput names.
pub fn button_name(code: u16) -> String {
    match code {
        0x100..=0x109 => format!("BTN_{}", code - 0x100),
        0x130 => "BTN_SOUTH".into(),
        0x131 => "BTN_EAST".into(),
        0x132 => "BTN_C".into(),
        0x133 => "BTN_NORTH".into(),
        0x134 => "BTN_WEST".into(),
        0x135 => "BTN_Z".into(),
        0x136 => "BTN_TL".into(),
        0x137 => "BTN_TR".into(),
        0x138 => "BTN_TL2".into(),
        0x139 => "BTN_TR2".into(),
        0x13a => "BTN_SELECT".into(),
        0x13b => "BTN_START".into(),
        0x13c => "BTN_MODE".into(),
        0x13d => "BTN_THUMBL".into(),
        0x13e => "BTN_THUMBR".into(),
        0x2c0..=0x2e7 => format!("BTN_TRIGGER_HAPPY{}", code - 0x2c0 + 1),
        _ => format!("KEY_{code}"),
    }
}

/// Is this key code a pad button (not a pen/touch tool code)?
pub fn is_pad_button(code: u16) -> bool {
    matches!(code, 0x100..=0x109 | 0x130..=0x13e | 0x2c0..=0x2e7)
}

fn classify(keys: &[u64]) -> Kind {
    if has_bit(keys, BTN_TOOL_PEN) {
        Kind::Pen
    } else if has_bit(keys, BTN_0) && !has_bit(keys, BTN_TOUCH) {
        Kind::Pad
    } else if has_bit(keys, BTN_TOOL_FINGER) {
        Kind::Touch
    } else {
        Kind::Other
    }
}

/// Parse the text of `/proc/bus/input/devices`; returns only tablet devices.
pub fn parse_proc(text: &str) -> Vec<Device> {
    let mut out = Vec::new();
    for block in text.split("\n\n") {
        let mut name = String::new();
        let (mut vendor, mut product) = (0u16, 0u16);
        let mut event = None;
        let (mut keys, mut abs) = (Vec::new(), Vec::new());
        for line in block.lines() {
            if let Some(rest) = line.strip_prefix("I: ") {
                for tok in rest.split_whitespace() {
                    if let Some(v) = tok.strip_prefix("Vendor=") {
                        vendor = u16::from_str_radix(v, 16).unwrap_or(0);
                    } else if let Some(p) = tok.strip_prefix("Product=") {
                        product = u16::from_str_radix(p, 16).unwrap_or(0);
                    }
                }
            } else if let Some(rest) = line.strip_prefix("N: Name=") {
                name = rest.trim().trim_matches('"').to_string();
            } else if let Some(rest) = line.strip_prefix("H: Handlers=") {
                event = rest
                    .split_whitespace()
                    .find(|h| h.starts_with("event"))
                    .map(|h| PathBuf::from(format!("/dev/input/{h}")));
            } else if let Some(rest) = line.strip_prefix("B: KEY=") {
                keys = parse_bitmap(rest);
            } else if let Some(rest) = line.strip_prefix("B: ABS=") {
                abs = parse_bitmap(rest);
            }
        }
        if name.is_empty() {
            continue;
        }
        let is_tablet = TABLET_VENDORS.contains(&vendor) || name.to_lowercase().contains("wacom");
        if !is_tablet {
            continue;
        }
        let kind = classify(&keys);
        let buttons = if kind == Kind::Pad {
            (0..768u16).filter(|&c| is_pad_button(c) && has_bit(&keys, c)).collect()
        } else {
            Vec::new()
        };
        out.push(Device {
            name,
            vendor,
            product,
            kind,
            event,
            buttons,
            has_ring: kind == Kind::Pad && has_bit(&abs, ABS_WHEEL),
            has_strip: kind == Kind::Pad && (has_bit(&abs, ABS_RX) || has_bit(&abs, ABS_RY)),
        });
    }
    out
}

pub fn discover() -> Vec<Device> {
    match fs::read_to_string("/proc/bus/input/devices") {
        Ok(t) => parse_proc(&t),
        Err(_) => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\
I: Bus=0003 Vendor=056a Product=0357 Version=0110
N: Name=\"Wacom Intuos Pro M Pen\"
H: Handlers=event4 mouse0
B: PROP=1
B: EV=1b
B: KEY=1e13 0 0 0 0 0
B: ABS=1000f000107

I: Bus=0003 Vendor=056a Product=0357 Version=0110
N: Name=\"Wacom Intuos Pro M Pad\"
H: Handlers=event5 js0
B: PROP=0
B: EV=b
B: KEY=800 1ff 0 0 0 0
B: ABS=10000000103

I: Bus=0003 Vendor=056a Product=0357 Version=0110
N: Name=\"Wacom Intuos Pro M Finger\"
H: Handlers=event10 mouse1
B: KEY=e520 0 0 0 0 0

I: Bus=0011 Vendor=0001 Product=0001 Version=ab41
N: Name=\"AT Translated Set 2 keyboard\"
H: Handlers=sysrq kbd event3 leds
B: KEY=402000000 3803078f800d001 feffffdfffefffff fffffffffffffffe
";

    #[test]
    fn bitmap_words_are_reversed() {
        assert_eq!(parse_bitmap("800 1ff 0 0 0 0"), vec![0, 0, 0, 0, 0x1ff, 0x800]);
        assert!(has_bit(&parse_bitmap("800 1ff 0 0 0 0"), BTN_0));
        assert!(!has_bit(&parse_bitmap("800 1ff 0 0 0 0"), BTN_0 + 9));
        assert!(!has_bit(&[], 5));
    }

    #[test]
    fn finds_only_the_tablet() {
        let devs = parse_proc(SAMPLE);
        assert_eq!(devs.len(), 3);
        let kinds: Vec<Kind> = devs.iter().map(|d| d.kind).collect();
        assert_eq!(kinds, vec![Kind::Pen, Kind::Pad, Kind::Touch]);
    }

    #[test]
    fn pad_details() {
        let devs = parse_proc(SAMPLE);
        let pad = &devs[1];
        assert_eq!(pad.event.as_deref().unwrap().to_str().unwrap(), "/dev/input/event5");
        assert_eq!(pad.buttons, (0x100..=0x108).collect::<Vec<u16>>());
        assert!(pad.has_ring);
        assert!(!pad.has_strip);
        assert_eq!(pad.model(), "Wacom Intuos Pro M");
        assert_eq!((pad.vendor, pad.product), (0x056a, 0x0357));
    }

    #[test]
    fn names() {
        assert_eq!(button_name(0x100), "BTN_0");
        assert_eq!(button_name(0x108), "BTN_8");
        assert_eq!(button_name(0x130), "BTN_SOUTH");
        assert_eq!(button_name(0x2c0), "BTN_TRIGGER_HAPPY1");
        assert_eq!(button_name(7), "KEY_7");
    }

    #[test]
    fn empty_input_is_fine() {
        assert!(parse_proc("").is_empty());
        assert!(parse_proc("garbage\n\nmore garbage").is_empty());
    }
}
