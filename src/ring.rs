//! Turns the touch ring (ABS_WHEEL, 72 positions around the circle) into discrete steps.

pub const RING_POSITIONS: i32 = 72;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    Clockwise,
    CounterClockwise,
}

#[derive(Debug)]
pub struct Ring {
    step: i32,
    last: Option<i32>,
    acc: i32,
}

impl Ring {
    pub fn new(step: u32) -> Ring {
        Ring { step: step.clamp(1, 36) as i32, last: None, acc: 0 }
    }

    pub fn set_step(&mut self, step: u32) {
        self.step = step.clamp(1, 36) as i32;
    }

    /// Feed one ABS_WHEEL value. Returns the turn and how many steps it completed.
    /// Value 0 means the finger left the ring: the reference point is reset.
    pub fn feed(&mut self, value: i32) -> Option<(Turn, u32)> {
        if value <= 0 {
            self.last = None;
            self.acc = 0;
            return None;
        }
        let Some(prev) = self.last.replace(value) else { return None };
        let mut delta = value - prev;
        if delta > RING_POSITIONS / 2 {
            delta -= RING_POSITIONS;
        } else if delta < -RING_POSITIONS / 2 {
            delta += RING_POSITIONS;
        }
        // Direction change drops the leftover so reversing feels immediate.
        if delta != 0 && self.acc != 0 && (delta > 0) != (self.acc > 0) {
            self.acc = 0;
        }
        self.acc += delta;
        let steps = self.acc / self.step;
        if steps == 0 {
            return None;
        }
        self.acc -= steps * self.step;
        let turn = if steps > 0 { Turn::Clockwise } else { Turn::CounterClockwise };
        Some((turn, steps.unsigned_abs()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_touch_only_sets_reference() {
        let mut r = Ring::new(6);
        assert_eq!(r.feed(10), None);
    }

    #[test]
    fn clockwise_steps() {
        let mut r = Ring::new(6);
        r.feed(10);
        assert_eq!(r.feed(13), None);
        assert_eq!(r.feed(16), Some((Turn::Clockwise, 1)));
        assert_eq!(r.feed(28), Some((Turn::Clockwise, 2)));
    }

    #[test]
    fn counter_clockwise_and_reversal() {
        let mut r = Ring::new(6);
        r.feed(30);
        assert_eq!(r.feed(34), None); // acc 4
        assert_eq!(r.feed(30), None); // reversed: acc reset then -4
        assert_eq!(r.feed(24), Some((Turn::CounterClockwise, 1)));
    }

    #[test]
    fn wraps_around_the_seam() {
        let mut r = Ring::new(6);
        r.feed(70);
        assert_eq!(r.feed(4), Some((Turn::Clockwise, 1))); // 70 -> 4 is +6 through the seam
        let mut r = Ring::new(6);
        r.feed(4);
        assert_eq!(r.feed(70), Some((Turn::CounterClockwise, 1)));
    }

    #[test]
    fn lifting_the_finger_resets() {
        let mut r = Ring::new(6);
        r.feed(10);
        r.feed(14);
        assert_eq!(r.feed(0), None);
        assert_eq!(r.feed(50), None); // new reference, no jump
        assert_eq!(r.feed(56), Some((Turn::Clockwise, 1)));
    }
}
