//! De teksten van de app, in het Engels en het Nederlands.

use std::sync::atomic::{AtomicBool, Ordering};

static DUTCH: AtomicBool = AtomicBool::new(false);

pub fn set_dutch(on: bool) {
    DUTCH.store(on, Ordering::Relaxed);
}

pub fn is_dutch() -> bool {
    DUTCH.load(Ordering::Relaxed)
}

/// Picks the text in the chosen language.
macro_rules! t {
    ($english:expr, $dutch:expr) => {
        if $crate::text::is_dutch() { $dutch } else { $english }
    };
}

/// The same, for texts with values in them.
macro_rules! tf {
    ($english:literal, $dutch:literal $(, $value:expr)*) => {
        if $crate::text::is_dutch() { format!($dutch $(, $value)*) } else { format!($english $(, $value)*) }
    };
}
