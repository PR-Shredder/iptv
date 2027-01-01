//! Verbetert het beeld voordat het op het scherm komt: ruis verminderen en opschalen met de videokaart zelf.
//!
//! NVIDIA and Intel offer video upscaling in their Windows drivers, Apple in MetalFX. Everything else uses `upscale.rs`.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(target_os = "macos")]
#[path = "enhance_macos.rs"]
mod system;
#[cfg(windows)]
#[path = "enhance_windows.rs"]
mod system;
#[cfg(not(any(windows, target_os = "macos")))]
mod system {
    use anyhow::{Result, bail};

    pub struct Scaler;

    impl Scaler {
        pub fn new() -> Result<(Self, &'static str)> {
            bail!("no video upscaler on this system")
        }

        pub fn run(&mut self, _: &[u8], _: [usize; 2], _: [usize; 2], _: &mut Vec<u8>) -> Result<()> {
            unreachable!()
        }
    }
}

static NAME: OnceLock<Option<&str>> = OnceLock::new();
static BROKEN: AtomicBool = AtomicBool::new(false);

/// The upscaler of this graphics card, once the first picture has arrived.
pub fn name() -> Option<&'static str> {
    NAME.get().copied().flatten().filter(|_| !BROKEN.load(Ordering::Relaxed))
}

/// What the viewer wants, set by the player screen.
#[derive(Clone, Copy, Default)]
pub struct Wanted {
    pub denoise: bool,
    /// Size on the screen, when the graphics card should upscale.
    pub size: Option<[usize; 2]>,
}

#[derive(Default)]
pub struct Enhancer {
    scaler: Option<system::Scaler>,
    previous: Vec<u8>,
    result: Vec<u8>,
}

impl Enhancer {
    /// Changes `pixels` (RGBA) in place and returns their new size.
    pub fn run(&mut self, pixels: &mut Vec<u8>, size: [usize; 2], wanted: Wanted) -> [usize; 2] {
        if wanted.denoise {
            denoise(&mut pixels[..size[0] * size[1] * 4], &mut self.previous);
        } else {
            self.previous.clear();
        }
        let detected = NAME.get().is_some();
        if self.scaler.is_none() && (!detected || wanted.size.is_some() && name().is_some()) {
            match system::Scaler::new() {
                Ok((scaler, name)) => {
                    NAME.get_or_init(|| Some(name));
                    self.scaler = Some(scaler);
                }
                Err(error) => {
                    log::info!("video upscaler: {error:#}");
                    NAME.get_or_init(|| None);
                    BROKEN.store(detected, Ordering::Relaxed);
                }
            }
        }
        let Some((scaler, to)) = self.scaler.as_mut().zip(wanted.size).filter(|(_, to)| to[1] > size[1] && name().is_some()) else {
            return size;
        };
        match scaler.run(pixels, size, to, &mut self.result) {
            Ok(()) => {
                std::mem::swap(pixels, &mut self.result);
                to
            }
            Err(error) => {
                log::warn!("video upscaler: {error:#}");
                BROKEN.store(true, Ordering::Relaxed);
                self.scaler = None;
                size
            }
        }
    }
}

/// Mixes small differences with the previous picture: noise changes every picture, detail stays. Movement is a large
/// difference and passes unchanged.
fn denoise(pixels: &mut [u8], previous: &mut Vec<u8>) {
    const LIMIT: u16 = 16;
    if previous.len() != pixels.len() {
        *previous = pixels.to_vec();
        return;
    }
    for (new, old) in pixels.iter_mut().zip(previous) {
        let difference = new.abs_diff(*old) as u16;
        // From a quarter of the new picture for the smallest difference, to all of it at the limit.
        let part = (4 + difference * 12 / LIMIT).min(16);
        *new = ((*new as u16 * part + *old as u16 * (16 - part) + 8) / 16) as u8;
        *old = *new;
    }
}

#[cfg(test)]
mod tests {
    use super::denoise;

    #[test]
    fn denoise_calms_noise_and_keeps_movement() {
        let mut previous = vec![];
        let mut spread = 0;
        for i in 0..40u8 {
            // A grey area with noise of 6 levels up and down.
            let mut pixels = vec![if i % 2 == 0 { 106 } else { 94 }; 16];
            denoise(&mut pixels, &mut previous);
            spread = pixels[0].abs_diff(100);
        }
        assert!(spread <= 4, "{spread}");
        let mut moved = vec![180; 16];
        denoise(&mut moved, &mut previous);
        assert_eq!(moved, [180; 16]);
    }

    /// Colors, orientation and size survive the graphics card. Uses any card, also one without an upscaler of its own.
    #[test]
    #[cfg(any(windows, target_os = "macos"))]
    #[ignore]
    fn upscales_on_the_graphics_card() {
        let (from, to) = ([320, 180], [1280, 720]);
        let corners = [[200, 40, 40], [40, 180, 60], [40, 60, 200], [220, 220, 220]];
        let corner = |x: usize, y: usize, size: [usize; 2]| corners[(x * 2 / size[0]) + 2 * (y * 2 / size[1])];
        let mut pixels = vec![];
        for y in 0..from[1] {
            for x in 0..from[0] {
                pixels.extend(corner(x, y, from));
                pixels.push(255);
            }
        }
        println!("detected: {:?}", super::system::Scaler::new().map(|s| s.1));
        let Some(mut scaler) = super::system::Scaler::any() else {
            println!("SKIPPED: this machine has no graphics card that can scale video");
            return;
        };
        let mut result = vec![];
        for _ in 0..3 {
            scaler.run(&pixels, from, to, &mut result).unwrap();
        }
        assert_eq!(result.len(), to[0] * to[1] * 4);
        for (x, y) in [(320, 180), (960, 180), (320, 540), (960, 540)] {
            let at = (y * to[0] + x) * 4;
            let expected = corner(x, y, to);
            for (a, b) in result[at..at + 3].iter().zip(expected) {
                assert!(a.abs_diff(b) <= 8, "{x},{y}: {:?} instead of {expected:?}", &result[at..at + 4]);
            }
            assert_eq!(result[at + 3], 255);
        }
    }
}
