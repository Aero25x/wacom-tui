//! Apply tablet settings (output, active area, handedness, mouse mode) through Hyprland.

use crate::area::{self, Area};
use crate::config::{TabletCfg, OUTPUT_ACTIVE};
use crate::hypr::{self, Monitor};
use std::collections::HashMap;

/// Hyprland's spelling of an empty string value.
const EMPTY: &str = "[[EMPTY]]";

/// The monitor the tablet maps to: the named one, or (for `@active`) the one with focus right now.
pub fn resolve<'a>(output: &str, monitors: &'a [Monitor]) -> Option<&'a Monitor> {
    if output == OUTPUT_ACTIVE {
        monitors.iter().find(|m| m.focused)
    } else {
        monitors.iter().find(|m| m.name == output)
    }
}

/// The option/value pairs for one tablet. Pure, so it can be tested and exported.
pub fn plan(cfg: &TabletCfg, tablet_w: f64, tablet_h: f64, monitors: &[Monitor]) -> (Vec<(&'static str, String)>, Area) {
    let mon = resolve(&cfg.output, monitors);
    // Aspect lock only makes sense for one specific monitor.
    let area = match mon {
        Some(m) => area::compute(tablet_w, tablet_h, m.width, m.height, cfg.keep_aspect, cfg.area_percent),
        None => area::compute(tablet_w, tablet_h, 0.0, 0.0, false, cfg.area_percent),
    };
    let full = tablet_w <= 0.0 || tablet_h <= 0.0 || area.is_full(tablet_w, tablet_h);
    let (size, pos) = if full {
        ("0 0".to_string(), "0 0".to_string())
    } else {
        (format!("{} {}", area.w, area.h), format!("{} {}", area.x, area.y))
    };
    let opts = vec![
        ("output", mon.map(|m| m.name.clone()).unwrap_or_else(|| EMPTY.to_string())),
        ("active_area_size", size),
        ("active_area_position", pos),
        ("left_handed", u8::from(cfg.left_handed).to_string()),
        ("relative_input", u8::from(cfg.relative).to_string()),
    ];
    (opts, area)
}

/// What was last sent to Hyprland, keyed by `device:option`, so unchanged options are not sent again.
pub type Applied = HashMap<String, String>;

/// Send only the options that differ from `applied`. Returns (tablets configured, options sent).
pub fn apply_with(cfg: &TabletCfg, tablets: &[(String, f64, f64)], monitors: &[Monitor], applied: &mut Applied) -> Result<(usize, usize), String> {
    if tablets.is_empty() {
        return Err("Hyprland sees no tablet".into());
    }
    if !cfg.output.is_empty() && resolve(&cfg.output, monitors).is_none() {
        return Err(format!("monitor {} is not connected", cfg.output));
    }
    let mut sent = 0;
    for (name, w, h) in tablets {
        let (opts, _) = plan(cfg, *w, *h, monitors);
        for (opt, val) in opts {
            let key = format!("{name}:{opt}");
            if applied.get(&key) == Some(&val) {
                continue;
            }
            hypr::set_device_option(name, opt, &val).map_err(|e| format!("{name}: {opt}: {e}"))?;
            applied.insert(key, val);
            sent += 1;
        }
    }
    Ok((tablets.len(), sent))
}

/// Apply to every tablet Hyprland reports, sending everything. Returns how many tablets were configured.
pub fn apply(cfg: &TabletCfg) -> Result<usize, String> {
    if !hypr::available() {
        return Err("Hyprland is not running".into());
    }
    apply_with(cfg, &hypr::tablet_sizes(), &hypr::monitors(), &mut Applied::new()).map(|(n, _)| n)
}

/// Text for a `device { }` block, to `source` from hyprland.conf so it survives reloads and restarts.
pub fn snippet(name: &str, opts: &[(&'static str, String)]) -> String {
    let mut s = format!("device {{\n    name = {name}\n");
    for (k, v) in opts {
        let v = if v == EMPTY { "" } else { v.as_str() };
        // vec2 options are written as "x, y" in config files
        let v = v.replace(' ', ", ");
        s.push_str(&format!("    {k} = {v}\n"));
    }
    s.push_str("}\n");
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mon(name: &str, w: f64, h: f64) -> Monitor {
        Monitor { name: name.into(), width: w, height: h, focused: false }
    }

    #[test]
    fn untouched_config_resets_everything() {
        let (opts, area) = plan(&TabletCfg::default(), 224.0, 148.0, &[mon("eDP-1", 1920.0, 1080.0)]);
        assert!(area.is_full(224.0, 148.0));
        let get = |k: &str| opts.iter().find(|(n, _)| *n == k).unwrap().1.clone();
        assert_eq!(get("output"), EMPTY);
        assert_eq!(get("active_area_size"), "0 0");
        assert_eq!(get("left_handed"), "0");
    }

    #[test]
    fn aspect_lock_for_chosen_monitor() {
        let cfg = TabletCfg { output: "eDP-1".into(), keep_aspect: true, ..TabletCfg::default() };
        let (opts, _) = plan(&cfg, 224.0, 148.0, &[mon("eDP-1", 1920.0, 1080.0)]);
        let get = |k: &str| opts.iter().find(|(n, _)| *n == k).unwrap().1.clone();
        assert_eq!(get("output"), "eDP-1");
        assert_eq!(get("active_area_size"), "224 126");
        assert_eq!(get("active_area_position"), "0 11");
    }

    #[test]
    fn active_output_follows_focus() {
        let cfg = TabletCfg { output: OUTPUT_ACTIVE.into(), ..TabletCfg::default() };
        let mut mons = vec![mon("eDP-1", 1920.0, 1080.0), mon("HDMI-A-1", 1440.0, 2560.0)];
        mons[1].focused = true;
        let (opts, _) = plan(&cfg, 224.0, 148.0, &mons);
        let get = |k: &str| opts.iter().find(|(n, _)| *n == k).unwrap().1.clone();
        assert_eq!(get("output"), "HDMI-A-1");
        assert_eq!(get("active_area_size"), "83.3 148"); // portrait monitor: narrow area
        // nothing focused (no monitors): tablet is left unmapped, not broken
        let (opts, _) = plan(&cfg, 224.0, 148.0, &[]);
        assert_eq!(opts[0].1, EMPTY);
    }

    #[test]
    fn unknown_tablet_size_means_full_area() {
        let cfg = TabletCfg { output: "eDP-1".into(), area_percent: 50, ..TabletCfg::default() };
        let (opts, _) = plan(&cfg, 0.0, 0.0, &[mon("eDP-1", 1920.0, 1080.0)]);
        assert_eq!(opts.iter().find(|(n, _)| *n == "active_area_size").unwrap().1, "0 0");
    }

    #[test]
    fn apply_with_rejects_missing_tablet_and_monitor() {
        let cfg = TabletCfg { output: "DP-9".into(), ..TabletCfg::default() };
        assert!(apply_with(&cfg, &[], &[], &mut Applied::new()).is_err());
        let tabs = vec![("t".to_string(), 224.0, 148.0)];
        assert!(apply_with(&cfg, &tabs, &[mon("eDP-1", 1920.0, 1080.0)], &mut Applied::new()).unwrap_err().contains("not connected"));
    }

    #[test]
    fn snippet_format() {
        let cfg = TabletCfg { output: "eDP-1".into(), left_handed: true, ..TabletCfg::default() };
        let (opts, _) = plan(&cfg, 224.0, 148.0, &[mon("eDP-1", 1920.0, 1080.0)]);
        let s = snippet("wacom-intuos-pro-m-pen", &opts);
        assert!(s.starts_with("device {\n    name = wacom-intuos-pro-m-pen\n"));
        assert!(s.contains("    active_area_size = 224, 126\n"));
        assert!(s.contains("    left_handed = 1\n"));
    }
}
