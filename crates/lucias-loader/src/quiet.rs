//! Opt-in code patches for build 1.0.2.1 that test or compare before storing
//! (`LUCIAS_QUIET_FLAGS=1`, `LUCIAS_QUIET_STORES=1`), off by default.
//!
//! Ported from Tamiami (`lucias-loader/src/hooks.rs`): only per-build offsets
//! and short byte signatures live here. Every hook checks the build's BLAKE3
//! hash and the exact bytes it replaces, and does nothing otherwise.

use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEM_RESERVE, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE, VirtualAlloc,
    VirtualProtect,
};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

/// First 16 hex digits of the BLAKE3 of the Series X 1.0.2.1 executable.
const BUILD_1_0_2_1: &str = "b99f876b74d4a77f";

fn is_build_1_0_2_1(hash: &blake3::Hash) -> bool {
    hash.to_hex().starts_with(BUILD_1_0_2_1)
}

/// One code patch: `rva` must hold exactly `expect` before `new` is written.
pub(crate) struct Patch<'a> {
    pub(crate) what: &'static str,
    pub(crate) rva: usize,
    pub(crate) expect: &'a [u8],
    pub(crate) new: &'a [u8],
}

/// Environment variable for [`quiet_flags`] (`1` turns it on; off by default).
pub(crate) const QUIET_FLAGS_ENV: &str = "LUCIAS_QUIET_FLAGS";

/// Two title functions set a flag bit on objects that mostly have it already,
/// every frame, causing unnecessary write-guard faults on unchanged pages.
/// Rewritten so the bit is tested first and stored only when unset.
const QUIET_FLAGS: &[Patch<'static>] = &[
    Patch {
        what: "quiet flags: 0x4e9d800 tests the bit before setting it (and holds the cave of 0x4e9d2ae)",
        rva: 0x4e9d800,
        expect: &[
            0x48, 0x8B, 0x51, 0x50, 0x48, 0x85, 0xD2, 0x74, 0x25, 0x0F, 0xB7, 0x42, 0x08, 0x48,
            0x85, 0xC0, 0x74, 0x1C, 0x48, 0x8B, 0x12, 0x45, 0x31, 0xC0, 0x4E, 0x8B, 0x0C, 0xC2,
            0x4D, 0x85, 0xC9, 0x74, 0x05, 0x41, 0x80, 0x49, 0x31, 0x80, 0x49, 0xFF, 0xC0, 0x4C,
            0x39, 0xC0, 0x75, 0xEA, 0x48, 0x8B, 0x51, 0x58, 0x48, 0x85, 0xD2, 0x74, 0x25, 0x0F,
            0xB7, 0x42, 0x08, 0x48, 0x85, 0xC0, 0x74, 0x1C, 0x48, 0x8B, 0x12, 0x45, 0x31, 0xC0,
            0x4E, 0x8B, 0x0C, 0xC2, 0x4D, 0x85, 0xC9, 0x74, 0x05, 0x41, 0x80, 0x49, 0x31, 0x80,
            0x49, 0xFF, 0xC0, 0x4C, 0x39, 0xC0, 0x75, 0xEA, 0x48, 0x8B, 0x51, 0x60, 0x48, 0x85,
            0xD2, 0x74, 0x25, 0x0F, 0xB7, 0x42, 0x08, 0x48, 0x85, 0xC0, 0x74, 0x1C, 0x48, 0x8B,
            0x12, 0x45, 0x31, 0xC0, 0x4E, 0x8B, 0x0C, 0xC2, 0x4D, 0x85, 0xC9, 0x74, 0x05, 0x41,
            0x80, 0x49, 0x31, 0x80, 0x49, 0xFF, 0xC0, 0x4C, 0x39, 0xC0, 0x75, 0xEA, 0x48, 0x8B,
            0x49, 0x68, 0x48, 0x85, 0xC9, 0x74, 0x24, 0x0F, 0xB7, 0x41, 0x08, 0x48, 0x85, 0xC0,
            0x74, 0x1B, 0x48, 0x8B, 0x09, 0x31, 0xD2, 0x4C, 0x8B, 0x04, 0xD1, 0x4D, 0x85, 0xC0,
            0x74, 0x05, 0x41, 0x80, 0x48, 0x31, 0x80, 0x48, 0xFF, 0xC2, 0x48, 0x39, 0xD0, 0x75,
            0xEA, 0xC3, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC,
        ],
        new: &[
            0x53, 0xBB, 0x50, 0x00, 0x00, 0x00, 0x48, 0x8B, 0x14, 0x19, 0x48, 0x85, 0xD2, 0x74,
            0x2C, 0x0F, 0xB7, 0x42, 0x08, 0x48, 0x85, 0xC0, 0x74, 0x23, 0x48, 0x8B, 0x12, 0x45,
            0x31, 0xC0, 0x4E, 0x8B, 0x0C, 0xC2, 0x4D, 0x85, 0xC9, 0x74, 0x0C, 0x41, 0xF6, 0x41,
            0x31, 0x80, 0x75, 0x05, 0x41, 0x80, 0x49, 0x31, 0x80, 0x49, 0xFF, 0xC0, 0x4C, 0x39,
            0xC0, 0x75, 0xE3, 0x83, 0xC3, 0x08, 0x83, 0xFB, 0x70, 0x75, 0xC3, 0x5B, 0xC3, 0x41,
            0xF6, 0x81, 0x9E, 0x00, 0x00, 0x00, 0x01, 0x0F, 0x85, 0x63, 0xFA, 0xFF, 0xFF, 0x41,
            0x80, 0x89, 0x9E, 0x00, 0x00, 0x00, 0x01, 0xE9, 0x56, 0xFA, 0xFF, 0xFF, 0xCC, 0xCC,
            0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC,
            0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC,
            0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC,
            0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC,
            0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC,
            0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC,
            0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC,
        ],
    },
    Patch {
        what: "quiet flags: 0x4e9d2ae jumps to its cave, which tests the bit before setting it",
        rva: 0x4e9d2ae,
        expect: &[0x41, 0x80, 0x89, 0x9E, 0x00, 0x00, 0x00, 0x01],
        new: &[0xE9, 0x92, 0x05, 0x00, 0x00, 0x90, 0x90, 0x90],
    },
];

/// Applies [`QUIET_FLAGS`] when `LUCIAS_QUIET_FLAGS=1`, both or none. Returns how many applied.
///
/// # Safety
/// `base` is the mapped image whose original BLAKE3 is `hash`, and no title code is running yet.
pub(crate) unsafe fn quiet_flags(base: usize, hash: &blake3::Hash) -> usize {
    if !std::env::var_os(QUIET_FLAGS_ENV).is_some_and(|v| v == "1") {
        return 0;
    }
    if !is_build_1_0_2_1(hash) {
        return 0;
    }
    // Both or none: the second jumps into the first's bytes.
    let matches = QUIET_FLAGS.iter().all(|p| {
        // SAFETY: inside the mapped 1.0.2.1 image (checked above).
        let now = unsafe { std::slice::from_raw_parts((base + p.rva) as *const u8, p.expect.len()) };
        now == p.expect
    });
    if !matches {
        tracing::warn!("{QUIET_FLAGS_ENV}: the bytes are not the original ones; nothing patched");
        return 0;
    }
    // SAFETY: forwarded from this function's contract.
    QUIET_FLAGS.iter().filter(|p| unsafe { apply(base, p) }).count()
}

/// Environment variable for [`quiet_stores`] (`1` turns it on; off by default).
pub(crate) const QUIET_STORES_ENV: &str = "LUCIAS_QUIET_STORES";

const STORES_A: usize = 0x4da63f5;
const STORES_A_BYTES: &[u8] = &[
    0x0F, 0xB6, 0x01, 0x88, 0x42, 0x08, 0x44, 0x0F, 0xB6, 0x41, 0x01, 0x44, 0x88, 0x42, 0x09, 0x66,
    0xC7, 0x42, 0x0A, 0x00, 0x00, 0x41, 0x01, 0xC0, 0x8B, 0x41, 0x04, 0x89, 0x42, 0x0C, 0x48, 0x89,
    0xF8,
];

const STORES_B: usize = 0x4e31e90;
const STORES_B_BYTES: &[u8] = &[
    0xC5, 0xF8, 0x28, 0x05, 0x48, 0xB7, 0x32, 0x01, 0x48, 0x89, 0xC8, 0xC5, 0xF8, 0x11, 0x01, 0xC3,
];
const STORES_B_CONSTANT: usize = 0x615d5e0;

fn stores_stub_a(back: u64) -> Vec<u8> {
    let mut c: Vec<u8> = vec![
        0x0F, 0xB6, 0x01,
        0x38, 0x42, 0x08, 0x74, 0x03, 0x88, 0x42, 0x08,
        0x44, 0x0F, 0xB6, 0x41, 0x01,
        0x44, 0x38, 0x42, 0x09, 0x74, 0x04, 0x44, 0x88, 0x42, 0x09,
        0x66, 0x83, 0x7A, 0x0A, 0x00, 0x74, 0x06, 0x66, 0xC7, 0x42, 0x0A, 0x00, 0x00,
        0x44, 0x8B, 0x49, 0x04,
        0x44, 0x39, 0x4A, 0x0C, 0x74, 0x04, 0x44, 0x89, 0x4A, 0x0C,
        0x41, 0x01, 0xC0,
        0x48, 0x89, 0xF8,
        0xFF, 0x25, 0, 0, 0, 0,
    ];
    c.extend_from_slice(&back.to_le_bytes());
    c
}

fn stores_stub_b(constant: u64) -> Vec<u8> {
    let mut c: Vec<u8> = vec![0x48, 0xB8];
    c.extend_from_slice(&constant.to_le_bytes());
    c.extend_from_slice(&[
        0xC5, 0xF8, 0x10, 0x01,
        0xC5, 0xF9, 0xEF, 0x00,
        0xC4, 0xE2, 0x79, 0x17, 0xC0,
        0xC5, 0xF8, 0x28, 0x00,
        0x48, 0x89, 0xC8,
        0x74, 0x04,
        0xC5, 0xF8, 0x11, 0x01,
        0xC3,
    ]);
    c
}

/// Applies [`quiet_stores`] when `LUCIAS_QUIET_STORES=1`: compares before storing at two
/// high-frequency write sites (`0x4da63f5` and `0x4e31e90`). Returns how many applied.
///
/// # Safety
/// `base` is the mapped image whose original BLAKE3 is `hash`, and no title code is running yet.
pub(crate) unsafe fn quiet_stores(base: usize, hash: &blake3::Hash) -> usize {
    if !std::env::var_os(QUIET_STORES_ENV).is_some_and(|v| v == "1") {
        return 0;
    }
    if !is_build_1_0_2_1(hash) {
        return 0;
    }
    // SAFETY: inside the mapped 1.0.2.1 image (checked above).
    let (a, b) = unsafe {
        (
            std::slice::from_raw_parts((base + STORES_A) as *const u8, STORES_A_BYTES.len()),
            std::slice::from_raw_parts((base + STORES_B) as *const u8, STORES_B_BYTES.len()),
        )
    };
    if a != STORES_A_BYTES || b != STORES_B_BYTES {
        tracing::warn!("{QUIET_STORES_ENV}: the bytes are not the original ones; nothing patched");
        return 0;
    }
    // SAFETY: a fresh page of ours.
    let page = unsafe {
        VirtualAlloc(std::ptr::null(), 0x1000, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE)
    } as *mut u8;
    if page.is_null() {
        return 0;
    }
    let stub_a = stores_stub_a((base + STORES_A + STORES_A_BYTES.len()) as u64);
    let stub_b = stores_stub_b((base + STORES_B_CONSTANT) as u64);
    // SAFETY: the page is 4 KiB, the stubs under 128 bytes each.
    unsafe {
        std::ptr::copy_nonoverlapping(stub_a.as_ptr(), page, stub_a.len());
        std::ptr::copy_nonoverlapping(stub_b.as_ptr(), page.add(128), stub_b.len());
        let mut old = 0;
        VirtualProtect(page as _, 0x1000, PAGE_EXECUTE_READ, &mut old);
        FlushInstructionCache(GetCurrentProcess(), page as _, 0x1000);
    }
    let mut new_a = vec![0xFF, 0x25, 0, 0, 0, 0];
    new_a.extend_from_slice(&(page as u64).to_le_bytes());
    new_a.resize(STORES_A_BYTES.len(), 0xCC);
    let mut new_b = vec![0x48, 0xB8];
    new_b.extend_from_slice(&(page as u64 + 128).to_le_bytes());
    new_b.extend_from_slice(&[0xFF, 0xE0]);
    new_b.resize(STORES_B_BYTES.len(), 0xCC);
    let patches = [
        Patch {
            what: "quiet stores: 0x4da6330's header copy compares before it stores",
            rva: STORES_A,
            expect: STORES_A_BYTES,
            new: &new_a,
        },
        Patch {
            what: "quiet stores: 0x4e31e90 compares before it stores",
            rva: STORES_B,
            expect: STORES_B_BYTES,
            new: &new_b,
        },
    ];
    // SAFETY: forwarded from this function's contract.
    patches.iter().filter(|p| unsafe { apply(base, p) }).count()
}

/// # Safety
/// `base` is the mapped image of build 1.0.2.1 and no title code is running yet.
pub(crate) unsafe fn apply(base: usize, p: &Patch<'_>) -> bool {
    let at = (base + p.rva) as *mut u8;
    // SAFETY: the offset is inside the mapped image of this exact build (.text).
    let now = unsafe { std::slice::from_raw_parts(at, p.expect.len()) };
    if now != p.expect || p.new.len() != p.expect.len() {
        tracing::warn!(what = p.what, "hook skipped: the bytes are not the expected ones");
        return false;
    }
    let mut old = 0;
    // SAFETY: changing the protection of those bytes only, restored below.
    if unsafe { VirtualProtect(at as _, p.new.len(), PAGE_EXECUTE_READWRITE, &mut old) } == 0 {
        return false;
    }
    // SAFETY: writable now; the bytes are the ones checked above.
    unsafe {
        std::ptr::copy_nonoverlapping(p.new.as_ptr(), at, p.new.len());
        VirtualProtect(at as _, p.new.len(), old, &mut old);
        FlushInstructionCache(GetCurrentProcess(), at as _, p.new.len());
    }
    tracing::info!(what = p.what, "hook applied");
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quiet_flags_patches_fit_and_jump_into_their_cave() {
        for p in QUIET_FLAGS {
            assert_eq!(p.expect.len(), p.new.len(), "{}", p.what);
        }
        let (region, site) = (&QUIET_FLAGS[0], &QUIET_FLAGS[1]);
        assert_eq!(site.new[0], 0xE9);
        let rel = i32::from_le_bytes(site.new[1..5].try_into().unwrap());
        let target = (site.rva as i64 + 5 + i64::from(rel)) as usize;
        assert!(target > region.rva && target < region.rva + region.new.len());
        assert_eq!(region.new[target - region.rva - 1], 0xC3, "the cave follows the ret");
        let back = |at: usize, len: usize| {
            let rel = i32::from_le_bytes(
                region.new[at - region.rva + len - 4..at - region.rva + len]
                    .try_into()
                    .unwrap(),
            );
            (at as i64 + len as i64 + i64::from(rel)) as usize
        };
        assert_eq!(back(target + 8, 6), site.rva + 8);
        assert_eq!(back(target + 22, 5), site.rva + 8);
        assert!(region.new.windows(5).any(|w| w == [0x41, 0x80, 0x49, 0x31, 0x80]));
    }

    #[test]
    fn quiet_flags_function_sets_what_the_original_sets() {
        use windows_sys::Win32::System::Memory::{
            MEM_RELEASE, PAGE_READONLY, PAGE_READWRITE, VirtualFree,
        };
        // SAFETY: fresh memory of ours, executable copies of 0xC0 bytes of code whose jumps stay inside the
        // function; objects laid out as the function reads them.
        unsafe {
            let exec = VirtualAlloc(
                std::ptr::null(),
                0x1000,
                MEM_COMMIT | MEM_RESERVE,
                PAGE_EXECUTE_READWRITE,
            ) as *mut u8;
            std::ptr::copy_nonoverlapping(QUIET_FLAGS[0].new.as_ptr(), exec, QUIET_FLAGS[0].new.len());
            let run: extern "system" fn(*mut u8) = std::mem::transmute(exec);
            let objs = VirtualAlloc(std::ptr::null(), 0x2000, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE)
                as *mut u8;
            let set_already = objs.add(0x1000);
            *set_already.add(0x31) = 0x81;
            let obj = |i: usize| objs.add(i * 0x40);
            let mut arrays: Vec<Vec<u64>> = vec![
                vec![obj(0) as u64, 0, obj(1) as u64, set_already as u64],
                vec![],
                vec![obj(2) as u64],
                vec![obj(3) as u64, obj(4) as u64, set_already as u64],
            ];
            let mut heads: Vec<[u64; 2]> =
                arrays.iter_mut().map(|a| [a.as_mut_ptr() as u64, a.len() as u64]).collect();
            let mut this = [0u64; 14];
            for (k, h) in heads.iter_mut().enumerate() {
                this[10 + k] = h.as_mut_ptr() as u64;
            }
            *obj(1).add(0x31) = 0x02;
            let mut old = 0;
            VirtualProtect(set_already as _, 0x1000, PAGE_READONLY, &mut old);
            run(this.as_mut_ptr().cast());
            for (i, want) in [(0, 0x80), (1, 0x82), (2, 0x80), (3, 0x80), (4, 0x80), (5, 0x00)] {
                assert_eq!(*obj(i).add(0x31), want, "object {i}");
            }
            assert_eq!(*set_already.add(0x31), 0x81);
            VirtualFree(objs as _, 0, MEM_RELEASE);
            VirtualFree(exec as _, 0, MEM_RELEASE);
        }
    }

    #[test]
    fn quiet_stores_stubs_store_only_what_differs() {
        use windows_sys::Win32::System::Memory::{
            MEM_RELEASE, PAGE_READONLY, PAGE_READWRITE, VirtualFree,
        };
        // SAFETY: fresh memory of ours; code whose only jump out goes to `back` of ours.
        unsafe {
            let exec = VirtualAlloc(
                std::ptr::null(),
                0x1000,
                MEM_COMMIT | MEM_RESERVE,
                PAGE_EXECUTE_READWRITE,
            ) as *mut u8;
            let back = exec.add(0x800);
            let back_code = [
                0x9C, 0x58, 0x83, 0xE0, 0x40, 0x48, 0xC1, 0xE0, 0x1A, 0x4C, 0x09, 0xC0, 0xC3,
            ];
            std::ptr::copy_nonoverlapping(back_code.as_ptr(), back, back_code.len());
            let a = stores_stub_a(back as u64);
            std::ptr::copy_nonoverlapping(a.as_ptr(), exec, a.len());
            let run_a: extern "system" fn(*const u8, *mut u8) -> u64 = std::mem::transmute(exec);
            let mem = VirtualAlloc(std::ptr::null(), 0x3000, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE)
                as *mut u8;
            let src = mem;
            *src = 3;
            *src.add(1) = 4;
            (src.add(4) as *mut u32).write(0xDEAD_BEEF);
            let dst = mem.add(0x1000);
            std::ptr::write_bytes(dst, 0x55, 16);
            let got = run_a(src, dst);
            assert_eq!(
                (
                    *dst.add(8),
                    *dst.add(9),
                    (dst.add(10) as *const u16).read(),
                    (dst.add(12) as *const u32).read(),
                ),
                (3, 4, 0, 0xDEAD_BEEF)
            );
            assert_eq!(got, 7, "r8d = 3 + 4, ZF clear");
            let same = mem.add(0x2000);
            std::ptr::copy_nonoverlapping(dst, same, 16);
            let mut old = 0;
            VirtualProtect(same as _, 0x1000, PAGE_READONLY, &mut old);
            assert_eq!(run_a(src, same), 7);
            VirtualFree(mem as _, 0, MEM_RELEASE);
            VirtualFree(exec as _, 0, MEM_RELEASE);
        }
    }
}
