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
/// The most a pass over the screen waits for its pipeline, in ms (0: the start's, 10 s).
static SCREEN_WAIT_MS: AtomicU32 = AtomicU32::new(0);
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

/// The start's value of a setting saved by this page ([`persist`]) that has no switch of its own.
fn start_env(name: &str) -> Option<u32> {
    std::env::var(name).ok().and_then(|v| v.trim().parse().ok())
}

/// How long a pass over the screen waits for its pipeline at most (`pipeline::make`): at the
/// start's 10 s, five new screen effects in a row stood the game 7-8 s on an RTX 3070 / 16 GB
/// with compiles queued under low free memory (2026-12-05). Shorter: the frame is drawn
/// without the effect until it is made.
pub(crate) fn screen_wait_ms() -> Option<u64> {
    static START: std::sync::OnceLock<Option<u32>> = std::sync::OnceLock::new();
    set_or_none(&SCREEN_WAIT_MS)
        .or_else(|| *START.get_or_init(|| start_env("LUCIAS_SCREEN_WAIT_MS").filter(|&ms| ms > 0)))
        .map(u64::from)
}

pub(crate) fn compile_low() -> Option<usize> {
    static START: std::sync::OnceLock<Option<u32>> = std::sync::OnceLock::new();
    set_or_none(&COMPILE_LOW)
        .or_else(|| *START.get_or_init(|| start_env("LUCIAS_COMPILE_LOW_MOST").filter(|&n| n > 0)))
        .map(|n| n as usize)
}

pub(crate) fn spare_on() -> bool {
    static START_OFF: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if CHANGED_SPARE.load(Relaxed) {
        return !SPARE_OFF.load(Relaxed);
    }
    !*START_OFF.get_or_init(|| start_env("LUCIAS_SPARE_TEXTURES") == Some(0))
}

pub(crate) fn fg_rearm_on() -> bool {
    static START_OFF: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if CHANGED_REARM.load(Relaxed) {
        return !FG_REARM_OFF.load(Relaxed);
    }
    !*START_OFF.get_or_init(|| start_env("LUCIAS_FRAMEGEN_REARM_OFF") == Some(1))
}

/// Experimental switches (EXP on the page), read at each use: 0 the start's, 1 off, 2 on.
static LATE_FENCE: AtomicU32 = AtomicU32::new(0);

fn exp(v: &AtomicU32, start: &'static std::sync::OnceLock<bool>, name: &str) -> bool {
    match v.load(Relaxed) {
        1 => false,
        2 => true,
        _ => *start.get_or_init(|| start_env(name) == Some(1)),
    }
}

/// `LUCIAS_LATE_FENCE`: work behind a fence whose signal is already in the line is not held
/// on the CPU (`crate::host::late_fence_met`).
pub(crate) fn late_fence() -> bool {
    static START: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    exp(&LATE_FENCE, &START, "LUCIAS_LATE_FENCE")
}

/// Switches read once at the start, offered on the page as experiments for the next start
/// (EXP, next start): the item's id and the switch saved for it ([`persist`]).
const NEXT_START: [(&str, &str); 6] = [
    ("tune.next_present_queue", "LUCIAS_PRESENT_QUEUE"),
    ("tune.exp_due_index", "LUCIAS_DUE_INDEX"),
    ("tune.next_pack_small", "LUCIAS_PACK_SMALL"),
    ("tune.next_off_line", "LUCIAS_OFF_LINE"),
    ("tune.next_no_mirror", "LUCIAS_NO_MIRROR"),
    ("tune.next_lazy_back", "LUCIAS_LAZY_BACK"),
];

/// What the settings file will start the next run with for `var` (else this run's).
fn next_start_value(var: &str) -> bool {
    let saved = crate::host::settings_file()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|text| {
            text.lines()
                .rev()
                .find_map(|line| line.trim().strip_prefix(var)?.strip_prefix('=').map(|v| v.trim() == "1"))
        });
    saved.unwrap_or_else(|| start_env(var) == Some(1))
}

/// [`next_start_value`] for a number.
fn next_start_number(var: &str) -> Option<u32> {
    crate::host::settings_file()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|text| {
            text.lines()
                .rev()
                .find_map(|line| line.trim().strip_prefix(var)?.strip_prefix('=')?.trim().parse().ok())
        })
        .or_else(|| start_env(var))
}

/// The page changed these switches: the start's value no longer counts.
static CHANGED_SPARE: AtomicBool = AtomicBool::new(false);
static CHANGED_REARM: AtomicBool = AtomicBool::new(false);

/// Saves a change into the settings file `lucias play` reads at every start (the one the F1
/// menu saves to, only that line changed), under the switch read at the start: the page's
/// settings hold from one start to the next. A failure is logged and changes nothing now.
pub fn persist(name: &str, value: &str) {
    // (Tests set values: never into the player's file.)
    if cfg!(test) {
        return;
    }
    let Some(path) = crate::host::settings_file() else { return };
    let done = (|| -> std::io::Result<()> {
        let path = crate::host::followed_link(&path)?;
        let previous = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(e),
        };
        let text = crate::host::merged_settings(&previous, &[(name, value)]);
        crate::host::write_whole(&path, text.as_bytes())
    })();
    if let Err(error) = done {
        tracing::warn!(name, %error, "live setting not saved for the next start");
    }
}

/// The value the menu shows for `id`: what is in force now.
pub(crate) fn get(id: &str) -> Option<f64> {
    let n = |v: Option<u64>| v.map(|v| v as f64);
    match id {
        "tune.room" => n(room_percent().or_else(start_room_percent)),
        "tune.soft" => n(soft_budget().or_else(crate::resource::soft_budget).map(|b| b >> 20)).or(Some(0.0)),
        "tune.pass" => n(pass_ms().or_else(crate::draw::start_pass_ms)).or(Some(0.0)),
        "tune.compile" => Some(compile_low().unwrap_or(crate::compilemem::SOFT_MOST) as f64),
        "tune.screen_wait" => Some(screen_wait_ms().unwrap_or(10_000) as f64),
        "tune.spare" => Some(f64::from(u8::from(spare_on()))),
        "tune.fg_rearm" => Some(f64::from(u8::from(fg_rearm_on()))),
        "tune.submit_core" => Some(f64::from(u8::from(crate::cores::submit_alone_live()))),
        "tune.exp_late_fence" => Some(f64::from(u8::from(late_fence()))),
        id if NEXT_START.iter().any(|(i, _)| *i == id) => {
            let var = NEXT_START.iter().find(|(i, _)| *i == id).map(|(_, v)| *v)?;
            Some(f64::from(u8::from(next_start_value(var))))
        }
        "tune.next_land_threads" => Some(f64::from(next_start_number("LUCIAS_LAND_THREADS").unwrap_or_else(|| {
            std::thread::available_parallelism().map_or(2, |n| n.get() / 4).clamp(1, 4) as u32
        }))),
        "tune.next_frames_ahead" => Some(f64::from(next_start_number("LUCIAS_SUBMIT_FRAMES").unwrap_or(1))),
        "tune.next_window_kb" => Some(f64::from(next_start_number("LUCIAS_WINDOW_KB").unwrap_or(4096))),
        "tune.next_list_threads" => Some(
            next_start_number("LUCIAS_THIN_THREADS")
                .unwrap_or_else(|| std::thread::available_parallelism().map_or(4, |n| (n.get() / 2).clamp(2, 16) as u32))
                .into(),
        ),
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
            persist("LUCIAS_TEXTURE_ROOM_PERCENT", &whole(50.0, 97.0).to_string());
            ROOM_PERCENT.store(whole(50.0, 97.0), Relaxed);
            format!("Textures may fill {} % of the card's budget.", whole(50.0, 97.0))
        }
        "tune.soft" => {
            persist("LUCIAS_TEXTURE_SOFT_MB", &whole(500.0, 16_000.0).to_string());
            SOFT_MB.store(whole(500.0, 16_000.0), Relaxed);
            format!("Host copies of textures past {} MB are let go when idle.", whole(500.0, 16_000.0))
        }
        "tune.pass" => {
            persist("LUCIAS_TEXSPK_PASS_MS", &whole(1.0, 100.0).to_string());
            PASS_MS.store(whole(1.0, 100.0), Relaxed);
            format!("Textures get {} ms a frame.", whole(1.0, 100.0))
        }
        "tune.screen_wait" => {
            persist("LUCIAS_SCREEN_WAIT_MS", &whole(50.0, 10_000.0).to_string());
            SCREEN_WAIT_MS.store(whole(50.0, 10_000.0), Relaxed);
            format!("Screen effects wait {} ms at most for their shaders.", whole(50.0, 10_000.0))
        }
        "tune.compile" => {
            persist("LUCIAS_COMPILE_LOW_MOST", &whole(1.0, 8.0).to_string());
            COMPILE_LOW.store(whole(1.0, 8.0), Relaxed);
            format!("{} shader compiles at once when free memory is low.", whole(1.0, 8.0))
        }
        "tune.spare" => {
            persist("LUCIAS_SPARE_TEXTURES", if value < 0.5 { "0" } else { "1" });
            CHANGED_SPARE.store(true, Relaxed);
            SPARE_OFF.store(value < 0.5, Relaxed);
            if value < 0.5 { "Spare frame time no longer goes to textures." } else { "Spare frame time goes to textures." }.to_owned()
        }
        "tune.fg_rearm" => {
            persist("LUCIAS_FRAMEGEN_REARM_OFF", if value < 0.5 { "1" } else { "0" });
            CHANGED_REARM.store(true, Relaxed);
            FG_REARM_OFF.store(value < 0.5, Relaxed);
            if value < 0.5 { "Frame generation is not switched again after stalls." } else { "Frame generation is switched again after stalls." }.to_owned()
        }
        "tune.submit_core" => {
            let said = crate::cores::set_submit_alone_live(value >= 0.5)?;
            persist("LUCIAS_SUBMIT_CORE_ALONE", if value >= 0.5 { "1" } else { "0" });
            said
        }
        "tune.exp_late_fence" => {
            persist("LUCIAS_LATE_FENCE", if value >= 0.5 { "1" } else { "0" });
            LATE_FENCE.store(if value >= 0.5 { 2 } else { 1 }, Relaxed);
            format!("EXP late fence {}.", if value >= 0.5 { "on" } else { "off" })
        }
        "tune.next_land_threads" => {
            persist("LUCIAS_LAND_THREADS", &whole(1.0, 16.0).to_string());
            format!("{} landing threads from the next start.", whole(1.0, 16.0))
        }
        "tune.next_frames_ahead" => {
            persist("LUCIAS_SUBMIT_FRAMES", &whole(0.0, 3.0).to_string());
            format!("The game may run {} frames ahead of what is sent, from the next start.", whole(0.0, 3.0))
        }
        "tune.next_window_kb" => {
            // A power of two from 64 KiB to 4 MiB (`crate::shadow::window`).
            let kb = whole(64.0, 4096.0).next_power_of_two().min(4096);
            persist("LUCIAS_WINDOW_KB", &kb.to_string());
            format!("Windows of title memory cut on a {kb} KiB grid from the next start.")
        }
        "tune.next_list_threads" => {
            persist("LUCIAS_THIN_THREADS", &whole(2.0, 16.0).to_string());
            format!("{} list-translating threads from the next start.", whole(2.0, 16.0))
        }
        id if NEXT_START.iter().any(|(i, _)| *i == id) => {
            let var = NEXT_START.iter().find(|(i, _)| *i == id).map_or("", |(_, v)| *v);
            persist(var, if value >= 0.5 { "1" } else { "0" });
            format!("{var} {} from the next start.", if value >= 0.5 { "on" } else { "off" })
        }
        "tune.coalesce" => {
            persist("LUCIAS_THIN_COALESCE", if value >= 0.5 { "1" } else { "0" });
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
