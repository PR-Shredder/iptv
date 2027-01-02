//! Herkent het intro van een serie: beelden die in meer afleveringen van een seizoen terugkomen.
//!
//! Every quarter of a second of the first minutes is remembered as 64 bits. After two episodes the part they share is
//! known, and from then on it is recognised while an episode plays. Nothing extra is downloaded for it.

/// Milliseconds between two looks.
pub const STEP: i64 = 250;
/// Looks per episode: the first 12 minutes.
pub const LOOKS: usize = 12 * 60 * 4;
/// An intro lasts at least 10 seconds and at most 3 minutes; a longer match is twice the same episode.
const SHORTEST: usize = 40;
const LONGEST: usize = 720;

const COLUMNS: usize = 9;
const ROWS: usize = 8;
const SAMPLES: usize = 4;

/// Brightness of a grid of points, and the average of each cell.
/// `line` is the length of a line in memory when there is only brightness, or 0 for RGBA.
fn cells([width, height]: [usize; 2], line: usize, pixels: &[u8], mut each: impl FnMut(i32)) -> [[i32; COLUMNS]; ROWS] {
    let mut cells = [[0; COLUMNS]; ROWS];
    for (r, row) in cells.iter_mut().enumerate() {
        for (c, cell) in row.iter_mut().enumerate() {
            for i in 0..SAMPLES * SAMPLES {
                let x = (c * SAMPLES + i % SAMPLES) * 2 + 1;
                let y = (r * SAMPLES + i / SAMPLES) * 2 + 1;
                let [x, y] = [x * width / (COLUMNS * SAMPLES * 2), y * height / (ROWS * SAMPLES * 2)];
                let light = if line > 0 {
                    // Black is 16 in a stream and white 235.
                    ((pixels[y * line + x] as i32 - 16) * 255 / 219).clamp(0, 255)
                } else {
                    let at = (y * width + x) * 4;
                    (pixels[at] as i32 * 2 + pixels[at + 1] as i32 * 5 + pixels[at + 2] as i32) / 8
                };
                each(light);
                *cell += light;
            }
        }
    }
    cells
}

/// What a picture looks like: where it gets darker from left to right. 0 when there is too little to see.
pub fn look(size: [usize; 2], line: usize, pixels: &[u8]) -> u64 {
    let (mut bits, mut clear) = (0, 0);
    for row in cells(size, line, pixels, |_| ()) {
        for pair in row.windows(2) {
            let change = pair[0] - pair[1];
            bits = bits << 1 | u64::from(change > 0);
            clear += i32::from(change.abs() > 3 * (SAMPLES * SAMPLES) as i32);
        }
    }
    if clear < 12 { 0 } else { bits }
}

/// Whether the picture can be end credits: light letters on black.
pub fn looks_like_credits(size: [usize; 2], line: usize, pixels: &[u8]) -> bool {
    let (mut dark, mut light) = (0, 0);
    cells(size, line, pixels, |value| {
        dark += usize::from(value < 30);
        light += usize::from(value > 110);
    });
    let all = COLUMNS * ROWS * SAMPLES * SAMPLES;
    dark * 100 > all * 82 && light * 200 > all
}

fn same(a: u64, b: u64) -> bool {
    (a ^ b).count_ones() <= 7
}

/// Cuts between shots. Two episodes can show the same room for a while, but an intro is a montage.
fn cuts(looks: &[u64]) -> usize {
    looks.windows(2).filter(|w| w[0] != 0 && w[1] != 0 && (w[0] ^ w[1]).count_ones() > 12).count()
}

/// The longest part of `a` that is also in `b`. Strict, because skipping a piece of the story is worse than no button.
pub fn shared(a: &[u64], b: &[u64]) -> Option<Vec<u64>> {
    let mut best = 0..0;
    for lag in -(b.len() as isize)..a.len() as isize {
        let from = lag.max(0) as usize;
        let to = a.len().min((b.len() as isize + lag).max(0) as usize);
        // Start, last match, matches and differences up to there, and differences since then of the current run.
        let mut run: Option<(usize, usize, usize, usize, usize)> = None;
        let mut finish = |run: &mut Option<(usize, usize, usize, usize, usize)>| {
            if let Some((start, last, matches, differences, _)) = run.take()
                && matches * 2 >= last - start
                && matches >= differences * 5
                && last + 1 - start > best.len()
            {
                best = start..last + 1;
            }
        };
        for i in from..to {
            let (x, y) = (a[i], b[(i as isize - lag) as usize]);
            let known = x != 0 && y != 0;
            if known && same(x, y) {
                run = Some(run.map_or((i, i, 1, 0, 0), |(start, _, matches, differences, since)| (start, i, matches + 1, differences + since, 0)));
            } else if let Some((_, last, .., since)) = &mut run {
                *since += usize::from(known);
                // Three quarters of a second of other pictures, or five seconds of black.
                if *since > 3 || i - *last > 20 {
                    finish(&mut run);
                }
            }
        }
        finish(&mut run);
    }
    Some(&a[best]).filter(|found| (SHORTEST..=LONGEST).contains(&found.len()) && cuts(found) >= 4).map(<[u64]>::to_vec)
}

/// Recognises a known intro while an episode plays.
#[derive(Default)]
pub struct Finder {
    intro: Vec<u64>,
    recent: Vec<(i64, u64)>,
    /// Where the intro starts and ends, in milliseconds.
    pub found: Option<(i64, i64)>,
}

impl Finder {
    pub fn new(intro: Vec<u64>) -> Self {
        Self { intro, ..Default::default() }
    }

    pub fn add(&mut self, time: i64, look: u64) {
        if look == 0 || self.intro.is_empty() {
            return;
        }
        self.recent.retain(|(t, _)| (time - 4000..time).contains(t));
        self.recent.push((time, look));
        if self.recent.len() < 8 {
            return;
        }
        let matches = |offset: usize| {
            let seen = |(t, look): &&(i64, u64)| {
                let back = ((time - t + STEP / 2) / STEP) as usize;
                offset.checked_sub(back).is_some_and(|i| self.intro[i] != 0 && same(self.intro[i], *look))
            };
            self.recent.iter().filter(seen).count()
        };
        // Of equal places the last one: better to skip a little too short than into the story.
        if let Some((count, offset)) = (0..self.intro.len()).map(|offset| (matches(offset), offset)).max()
            && count * 4 >= self.recent.len() * 3
        {
            let start = time - offset as i64 * STEP;
            self.found = Some((start, start + self.intro.len() as i64 * STEP));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Different, unrelated looks.
    fn looks(seed: u64, count: u64) -> Vec<u64> {
        (1..=count).map(|i| (seed * 1000 + i).wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(i as u32 % 64).wrapping_mul(0xD1B5_4A32_D192_ED03)).collect()
    }

    fn episode(before: u64, intro: &[u64], seed: u64) -> Vec<u64> {
        // Another encoding changes a few bits, and some pictures are black.
        let noisy = intro.iter().enumerate().map(|(i, look)| if i % 9 == 4 { 0 } else { look ^ (1 << (i % 60)) ^ seed });
        looks(seed, before).into_iter().chain(noisy).chain(looks(seed + 50, 300)).collect()
    }

    #[test]
    fn learns_and_recognises_an_intro() {
        let intro = looks(9, 120);
        let (first, second, third) = (episode(200, &intro, 1), episode(37, &intro, 2), episode(90, &intro, 3));
        let learned = shared(&first, &second).unwrap();
        assert!((118..=122).contains(&learned.len()), "{}", learned.len());
        assert_eq!(shared(&first, &looks(7, 500)), None);
        assert_eq!(shared(&looks(5, 1000), &looks(5, 1000)), None, "the same episode twice");

        let mut finder = Finder::new(learned);
        for (i, look) in third.iter().enumerate() {
            finder.add(i as i64 * STEP, *look);
            assert!(i > 90 || finder.found.is_none(), "too early at {i}");
        }
        let (start, end) = finder.found.unwrap();
        assert!((start - 90 * STEP).abs() <= 2 * STEP && (end - 210 * STEP).abs() <= 2 * STEP, "{start} {end}");
    }

    #[test]
    fn looks_at_pictures() {
        let size = [320, 180];
        let picture = |f: fn(usize, usize) -> u8| (0..size[0] * size[1]).flat_map(|i| [f(i % size[0], i / size[0]); 4]).collect::<Vec<_>>();
        assert_eq!(look(size, 0, &picture(|_, _| 0)), 0);
        let stripes = look(size, 0, &picture(|x, y| ((x / 30 + y / 40) % 2 * 200) as u8));
        assert!(stripes != 0 && same(stripes, look(size, 0, &picture(|x, y| ((x / 30 + y / 40) % 2 * 190 + 9) as u8))));
        // The same picture as brightness only, as a television box gets it.
        let light: Vec<u8> = picture(|x, y| ((x / 30 + y / 40) % 2 * 200) as u8).chunks(4).map(|p| (16 + p[0] as u32 * 219 / 255) as u8).collect();
        assert!(same(stripes, look(size, size[0], &light)));
        assert!(!looks_like_credits(size, 0, &picture(|_, _| 0)));
        assert!(looks_like_credits(size, 0, &picture(|x, y| if (130..190).contains(&x) && y % 30 < 14 { 230 } else { 4 })));
        assert!(!looks_like_credits(size, 0, &picture(|x, _| (x / 2) as u8)));
    }
}
