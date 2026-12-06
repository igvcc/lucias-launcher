//! Startup hardware & driver health advisor for `lucias`.
//!
//! Checks (read-only, sub-millisecond, no admin required):
//! 1. Whether an NVIDIA GPU still has the default 512 MiB shader heap (`0x001ABC0F`),
//!    which can cause `0x887A0005` Device Lost crashes and stalls.
//! 2. Whether desktop RAM is running below its SMBIOS rated speed (XMP/EXPO off).
//!
//! Set `LUCIAS_NO_ADVISOR=1` to silence.

#[cfg(windows)]
pub fn check() {
    if std::env::var("LUCIAS_NO_ADVISOR").is_ok_and(|v| v.trim() == "1") {
        return;
    }

    // 1. NVIDIA shader heap check
    let own = std::env::current_exe()
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_else(|| "lucias.exe".to_owned());
    if let Some(heap_mb) = crate::nvprofile::query_heap_mb(&own)
        && heap_mb.is_none_or(|mb| mb < 1024)
    {
        eprintln!(
            "WARNING: NVIDIA shader heap (0x001ABC0F) for {own} is below 1024 MiB ({heap_mb:?}); run `lucias nv-profile --mb 1024` as Administrator to avoid shader heap thrashing / 0x887A0005"
        );
    }

    // 2. SMBIOS Type 17 RAM speed vs rated speed check (XMP/EXPO off detection)
    if let Some((configured, rated)) = check_ram_below_rated() {
        eprintln!(
            "WARNING: RAM is running at {configured} MT/s (SMBIOS rated {rated} MT/s); enabling XMP/EXPO in BIOS improves CPU frame time"
        );
    }
}

#[cfg(not(windows))]
pub fn check() {}

/// Reads SMBIOS Type 17 (Memory Device) tables via `GetSystemFirmwareTable('RSMB', 0)`.
/// Returns `Some((configured_mts, rated_mts))` if any populated DIMM is running
/// meaningfully below its rated speed (e.g., 2133 vs 3200 MT/s).
#[cfg(windows)]
fn check_ram_below_rated() -> Option<(u16, u16)> {
    const RSMB: u32 = u32::from_be_bytes(*b"RSMB");
    unsafe extern "system" {
        fn GetSystemFirmwareTable(
            provider: u32,
            id: u32,
            buf: *mut u8,
            size: u32,
        ) -> u32;
    }
    // SAFETY: passing null buffer with size 0 queries the required byte count.
    let size = unsafe { GetSystemFirmwareTable(RSMB, 0, std::ptr::null_mut(), 0) };
    if !(16..=4 * 1024 * 1024).contains(&size) {
        return None;
    }
    let mut buf = vec![0u8; size as usize];
    // SAFETY: `buf` is allocated to `size` bytes, matching the queried length.
    let got = unsafe { GetSystemFirmwareTable(RSMB, 0, buf.as_mut_ptr(), size) };
    if got < 16 {
        return None;
    }
    // RawSMBIOSData header is 8 bytes; table data starts at offset 8.
    let data = &buf[8..got as usize];
    let mut i = 0usize;
    let mut worst: Option<(u16, u16)> = None;
    while i + 4 <= data.len() {
        let kind = data[i];
        let len = data[i + 1] as usize;
        if len < 4 || i + len > data.len() {
            break;
        }
        // SMBIOS Type 17: Memory Device
        // Offset 0x0C: Size (u16, 0 = empty slot)
        // Offset 0x15: Speed (rated MT/s, u16)
        // Offset 0x20: Configured Memory Speed (MT/s, u16, SMBIOS 2.7+)
        if kind == 17 && len >= 0x22 {
            let mem_size = u16::from_le_bytes([data[i + 0x0C], data[i + 0x0D]]);
            let rated = u16::from_le_bytes([data[i + 0x15], data[i + 0x16]]);
            let configured = u16::from_le_bytes([data[i + 0x20], data[i + 0x21]]);
            if mem_size != 0
                && (2400..20000).contains(&rated)
                && configured >= 1600
                && configured + 200 < rated
            {
                worst = Some(match worst {
                    Some((c, r)) if c <= configured => (c, r),
                    _ => (configured, rated),
                });
            }
        }
        let mut j = i + len;
        while j + 1 < data.len() {
            if data[j] == 0 && data[j + 1] == 0 {
                j += 2;
                break;
            }
            j += 1;
        }
        i = j;
    }
    worst
}
