//! Health counters: what `/metrics` exposes and the panic hook feeds.
//! Nothing here leaves the box.

pub mod counters;
pub mod metrics;

pub use counters::{Counters, Health, PluginHealth, PluginOutcome, Rejection, Shed};

/// `file:line` when `file` is a path inside this crate, which rustc records
/// relative to the crate root. Dependencies and the standard library come
/// through as absolute paths and are not ours to report.
pub fn own_location(file: &str, line: u32) -> Option<String> {
    let relative = !file.starts_with('/') && !file.starts_with('\\') && !file.contains(":\\");
    relative.then(|| format!("{file}:{line}"))
}

/// Counts panics by location on top of whatever hook was already installed,
/// so the default stderr report still happens. Installing twice chains twice,
/// so call it once at startup.
pub fn install_panic_hook(counters: &'static Counters) {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let Some(key) = info
            .location()
            .and_then(|l| own_location(l.file(), l.line()))
        {
            counters.panic(&key);
        }
        previous(info);
    }));
}
