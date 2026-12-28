use std::fmt::Display;
use std::sync::OnceLock;
use std::time::Instant;

static START: OnceLock<Instant> = OnceLock::new();

/// Temporary, opt-in startup timing for physical diagnosis.
pub fn event(stage: &str, detail: impl Display) {
    if std::env::var_os("RETROTREE_STARTUP_TRACE").is_none() {
        return;
    }
    let elapsed = START.get_or_init(Instant::now).elapsed().as_micros();
    eprintln!("RETROTREE_STARTUP_TRACE elapsed_us={elapsed} stage={stage} {detail}");
}
