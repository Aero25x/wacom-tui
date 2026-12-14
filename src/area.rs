//! Map the tablet surface to a monitor: aspect-ratio lock and a smaller centered area.
//! All sizes are millimetres on the tablet surface.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Area {
    pub fn is_full(&self, tablet_w: f64, tablet_h: f64) -> bool {
        (self.w - tablet_w).abs() < 0.05 && (self.h - tablet_h).abs() < 0.05
    }
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

/// Largest area with the monitor's aspect ratio (if `keep_aspect`), scaled to `percent` and centered.
pub fn compute(tablet_w: f64, tablet_h: f64, mon_w: f64, mon_h: f64, keep_aspect: bool, percent: u32) -> Area {
    let (mut w, mut h) = (tablet_w, tablet_h);
    if keep_aspect && mon_w > 0.0 && mon_h > 0.0 && tablet_w > 0.0 && tablet_h > 0.0 {
        let ratio = mon_w / mon_h;
        if tablet_w / tablet_h > ratio {
            w = tablet_h * ratio;
        } else {
            h = tablet_w / ratio;
        }
    }
    let k = f64::from(percent.clamp(10, 100)) / 100.0;
    w *= k;
    h *= k;
    Area {
        x: round1((tablet_w - w) / 2.0),
        y: round1((tablet_h - h) / 2.0),
        w: round1(w),
        h: round1(h),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_tablet_when_nothing_requested() {
        let a = compute(224.0, 148.0, 1920.0, 1080.0, false, 100);
        assert_eq!(a, Area { x: 0.0, y: 0.0, w: 224.0, h: 148.0 });
        assert!(a.is_full(224.0, 148.0));
    }

    #[test]
    fn aspect_lock_for_wide_monitor() {
        // tablet 224x148 (1.51) vs monitor 16:9 (1.78): tablet is "taller", so height shrinks
        let a = compute(224.0, 148.0, 1920.0, 1080.0, true, 100);
        assert_eq!(a.w, 224.0);
        assert_eq!(a.h, 126.0);
        assert_eq!(a.x, 0.0);
        assert_eq!(a.y, 11.0);
    }

    #[test]
    fn aspect_lock_for_tall_monitor() {
        // portrait monitor: width shrinks instead
        let a = compute(224.0, 148.0, 1080.0, 1920.0, true, 100);
        assert_eq!(a.h, 148.0);
        assert_eq!(a.w, 83.3);
        assert_eq!(a.x, 70.4);
    }

    #[test]
    fn percent_shrinks_around_center() {
        let a = compute(200.0, 100.0, 2.0, 1.0, true, 50);
        assert_eq!(a, Area { x: 50.0, y: 25.0, w: 100.0, h: 50.0 });
    }

    #[test]
    fn degenerate_input_is_safe() {
        let a = compute(0.0, 0.0, 0.0, 0.0, true, 100);
        assert_eq!((a.w, a.h), (0.0, 0.0));
        let b = compute(100.0, 100.0, 1.0, 1.0, true, 0);
        assert_eq!(b.w, 10.0); // percent is clamped to 10
    }
}
