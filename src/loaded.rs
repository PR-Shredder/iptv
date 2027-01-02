//! Hoeveel van een film al binnen is, voorbij de plek waar hij speelt.
//!
//! VLC only counts bytes: what came in, and what went to the decoders. The difference waits in its buffer; how much time that is
//! follows from how many bytes the film used until now.

/// Films often begin with titles that need few bytes. What is usual for their size counts as much as this much of watching.
const USUAL_MS: i64 = 120_000;

/// In bytes per millisecond, for a picture this wide.
fn usual(width: u32) -> i64 {
    match width {
        0..1100 => 150,
        1100..1700 => 300,
        1700..3000 => 500,
        _ => 1500,
    }
}

/// What the viewer may expect when the connection fails for a moment.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Health {
    Ample,
    Tight,
    Empty,
}

#[derive(Default)]
pub struct Loaded {
    last: Option<(i32, i64)>,
    bytes: i64,
    time: i64,
    /// Came in and was never used, because of a jump.
    lost: i64,
    waiting: i64,
    width: u32,
}

impl Loaded {
    /// About once a second. `read` and `used` are VLC's counters, which start again below zero after 2 GB.
    pub fn measure(&mut self, read: i32, used: i32, position: i64, width: u32) {
        self.width = width;
        if let Some((old, from)) = self.last
            && position >= from
        {
            self.bytes += i64::from(used.wrapping_sub(old).max(0));
            self.time += position - from;
        }
        if self.last.is_none_or(|(_, from)| position >= from) {
            self.last = Some((used, position));
        }
        self.waiting = i64::from(read.wrapping_sub(used));
    }

    /// The viewer goes this much further, or back.
    pub fn jump(&mut self, ms: i64) {
        self.lost = if ms >= 0 && ms < self.ahead() { self.lost + (ms as f64 * self.rate()) as i64 } else { self.waiting };
        self.last = None;
    }

    /// Bytes per millisecond.
    fn rate(&self) -> f64 {
        (self.bytes + usual(self.width) * USUAL_MS) as f64 / (self.time + USUAL_MS) as f64
    }

    /// How safe that is, when `left` milliseconds of the film are still to come.
    pub fn health(&self, left: i64) -> Health {
        match self.ahead() {
            ahead if ahead >= 10_000 || ahead >= left - 1_000 => Health::Ample,
            ahead if ahead >= 3_000 => Health::Tight,
            _ => Health::Empty,
        }
    }

    /// An estimate in milliseconds.
    pub fn ahead(&self) -> i64 {
        ((self.waiting - self.lost).max(0) as f64 / self.rate()) as i64
    }
}

#[cfg(test)]
mod tests {
    use super::{Health, Loaded};

    #[test]
    fn knows_what_is_loaded_after_playing_and_jumping() {
        let mut loaded = Loaded::default();
        // 300 kB a second with 6 MB waiting, so 20 seconds; the counters pass their largest value on the way.
        let start = i32::MAX - 5_000_000;
        let used = |s: i32| start.wrapping_add(s * 300_000);
        let play = |loaded: &mut Loaded, s: i32| loaded.measure(used(s).wrapping_add(6_000_000), used(s), i64::from(s) * 1000, 1280);
        (0..30).for_each(|s| play(&mut loaded, s));
        assert_eq!(loaded.ahead(), 20_000);
        loaded.jump(5_000);
        assert_eq!(loaded.ahead(), 15_000, "a short jump uses what is there");
        loaded.jump(600_000);
        assert_eq!(loaded.ahead(), 0, "a long one starts again");
        loaded.measure(used(30).wrapping_add(6_900_000), used(30), 635_000, 1280);
        assert_eq!(loaded.ahead(), 3_000);
        loaded.jump(-60_000);
        assert_eq!(loaded.ahead(), 0);
    }

    #[test]
    fn tells_how_safe_the_buffer_is() {
        // 500 kB a second, which is usual for this width, so the estimate is exact.
        let with = |seconds: i32| {
            let mut loaded = Loaded::default();
            loaded.measure(seconds * 500_000, 0, 0, 1920);
            loaded
        };
        for (seconds, left, health) in [(20, 600_000, Health::Ample), (6, 600_000, Health::Tight), (1, 600_000, Health::Empty), (0, 600_000, Health::Empty), (2, 2_500, Health::Ample)] {
            assert_eq!(with(seconds).health(left), health, "{seconds} s with {left} ms to go");
        }
    }

    #[test]
    fn is_not_fooled_by_quiet_titles() {
        let mut loaded = Loaded::default();
        // 10 kB a second, while 20 MB of a film of 500 kB a second came in.
        (0..15).for_each(|s| loaded.measure(20_000_000 + s * 10_000, s * 10_000, i64::from(s) * 1000, 1920));
        assert!((38_000..50_000).contains(&loaded.ahead()), "{}", loaded.ahead());
    }
}
