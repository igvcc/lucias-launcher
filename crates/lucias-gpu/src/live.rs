//! Settings the F4 menu's Tuning page changes while the title runs, so that what helps on a PC
//! can be told without a restart (2026-12-05: an RTX 3070 / 16 GB player asked for it after
//! a session whose card memory stood past its budget and whose PC ran out of commit).
//!
//! Each is a number or a switch read where the start's setting was read, ahead of it: 0 (or
//! off) is "as the start said". A change is logged (`live setting`), so a play log shows what
//! was on when.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

/// The share of the card's budget textures may fill, in percent (0: the start's).
static ROOM_PERCENT: AtomicU32 = AtomicU32::new(0);
/// The soft budget of host copies of textures, in MB (0: the start's).
static SOFT_MB: AtomicU32 = AtomicU32::new(0);
/// The texture pass's time a frame, in ms (0: the start's).
static PASS_MS: AtomicU32 = AtomicU32::new(0);
/// Compiles at once under the soft floor of free memory (0: the start's).
static COMPILE_LOW: AtomicU32 = AtomicU32::new(0);
/// The time frames have left over is not given to textures.
static SPARE_OFF: AtomicBool = AtomicBool::new(false);
/// Frame generation stuck on one frame a present is not switched again.
static FG_REARM_OFF: AtomicBool = AtomicBool::new(false);
/// A state call written again right after itself is left out of the list stream:
/// 0 the start's (`LUCIAS_THIN_COALESCE`), 1 off, 2 on.
static COALESCE: AtomicU32 = AtomicU32::new(0);

/// `Some` once the menu set it.
pub(crate) fn coalesce() -> Option<bool> {
    match COALESCE.load(Relaxed) {
        1 => Some(false),
        2 => Some(true),
        _ => None,
    }
}

fn set_or_none(v: &AtomicU32) -> Option<u32> {
    match v.load(Relaxed) {
        0 => None,
        n => Some(n),
    }
}

pub(crate) fn room_percent() -> Option<u64> {
    set_or_none(&ROOM_PERCENT).map(u64::from)
}

pub(crate) fn soft_budget() -> Option<u64> {
    set_or_none(&SOFT_MB).map(|mb| u64::from(mb) << 20)
}

pub(crate) fn pass_ms() -> Option<u64> {
    set_or_none(&PASS_MS).map(u64::from)
}

pub(crate) fn compile_low() -> Option<usize> {
    set_or_none(&COMPILE_LOW).map(|n| n as usize)
}

pub(crate) fn spare_on() -> bool {
    !SPARE_OFF.load(Relaxed)
}

pub(crate) fn fg_rearm_on() -> bool {
    !FG_REARM_OFF.load(Relaxed)
}

/// The value the menu shows for `id`: what is in force now.
pub(crate) fn get(id: &str) -> Option<f64> {
    let n = |v: Option<u64>| v.map(|v| v as f64);
    match id {
        "tune.room" => n(room_percent().or_else(start_room_percent)),
        "tune.soft" => n(soft_budget().or_else(crate::resource::soft_budget).map(|b| b >> 20)).or(Some(0.0)),
        "tune.pass" => n(pass_ms().or_else(crate::draw::start_pass_ms)).or(Some(0.0)),
        "tune.compile" => Some(compile_low().unwrap_or(crate::compilemem::SOFT_MOST) as f64),
        "tune.spare" => Some(f64::from(u8::from(spare_on()))),
        "tune.fg_rearm" => Some(f64::from(u8::from(fg_rearm_on()))),
        "tune.submit_core" => Some(f64::from(u8::from(crate::cores::submit_alone_live()))),
        "tune.coalesce" => Some(f64::from(u8::from(coalesce().unwrap_or_else(|| {
            std::env::var_os("LUCIAS_THIN_COALESCE").is_some_and(|v| v == "1")
        })))),
        _ => None,
    }
}

#[cfg(windows)]
fn start_room_percent() -> Option<u64> {
    Some(crate::resource::room_percent())
}

#[cfg(not(windows))]
fn start_room_percent() -> Option<u64> {
    None
}

/// Sets `id` to `value` from the menu; what it now is, for the menu's line.
pub(crate) fn set(id: &str, value: f64) -> Result<String, String> {
    let whole = |lo: f64, hi: f64| value.round().clamp(lo, hi) as u32;
    let said = match id {
        "tune.room" => {
            ROOM_PERCENT.store(whole(50.0, 97.0), Relaxed);
            format!("Textures may fill {} % of the card's budget.", whole(50.0, 97.0))
        }
        "tune.soft" => {
            SOFT_MB.store(whole(500.0, 16_000.0), Relaxed);
            format!("Host copies of textures past {} MB are let go when idle.", whole(500.0, 16_000.0))
        }
        "tune.pass" => {
            PASS_MS.store(whole(1.0, 100.0), Relaxed);
            format!("Textures get {} ms a frame.", whole(1.0, 100.0))
        }
        "tune.compile" => {
            COMPILE_LOW.store(whole(1.0, 8.0), Relaxed);
            format!("{} shader compiles at once when free memory is low.", whole(1.0, 8.0))
        }
        "tune.spare" => {
            SPARE_OFF.store(value < 0.5, Relaxed);
            if value < 0.5 { "Spare frame time no longer goes to textures." } else { "Spare frame time goes to textures." }.to_owned()
        }
        "tune.fg_rearm" => {
            FG_REARM_OFF.store(value < 0.5, Relaxed);
            if value < 0.5 { "Frame generation is not switched again after stalls." } else { "Frame generation is switched again after stalls." }.to_owned()
        }
        "tune.submit_core" => crate::cores::set_submit_alone_live(value >= 0.5)?,
        "tune.coalesce" => {
            COALESCE.store(if value >= 0.5 { 2 } else { 1 }, Relaxed);
            if value >= 0.5 { "Repeated state calls are left out." } else { "Every state call is translated." }.to_owned()
        }
        _ => return Err("Not a setting of this page.".into()),
    };
    tracing::info!(id, value, "live setting (F4 Tuning): {said}");
    Ok(said)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_clamp_and_go_back_to_the_start_at_zero() {
        assert!(set("tune.pass", 500.0).is_ok());
        assert_eq!(pass_ms(), Some(100));
        PASS_MS.store(0, Relaxed);
        assert_eq!(pass_ms(), None);
        assert!(set("tune.spare", 0.0).is_ok());
        assert!(!spare_on());
        assert!(set("tune.spare", 1.0).is_ok());
        assert!(spare_on());
        assert!(set("tune.nothing", 1.0).is_err());
    }
}
