//! The title's own frame rate (its graphics settings hold 30 on Series X):
//! one number that becomes a frame time, the interval the title asks the
//! device for, a second limiter on the performance counter, and the
//! simulation's shortest step. All four are changed together here, before
//! the image is mapped, so a faster clock is a faster picture and not a
//! faster game (with only the clock changed the title keeps 30: a frame
//! that overruns 33.3 ms then waits for the next 33.3 ms tick, and the
//! present locks at 66.7 ms).
//!
//! What the title does (game_scarlett_master.exe 1.0.2.1, image offsets):
//!
//! - Its graphics settings hold a frame rate (+0x210 of the settings
//!   object, 30 on Series X). Two functions that apply the settings,
//!   +0x1e0fb30 and +0x22434a0, turn it into a frame time:
//!   `frame_us = 1e6 / clamp(rate)`, 0 and 1000 or more being 1000 (the
//!   code's "no limit"), stored at +0x98f84ac.
//! - +0x247ab10 sets the frame interval from it: the display's rate is 60,
//!   or 120 if its mode list has a 120 Hz mode; the divisor is
//!   `min(display / rate, 4)`, or 1 for a rate above the display's; the
//!   interval is the display's period times the divisor and goes to
//!   `SetFrameIntervalX`. At 30 and 60 Hz: 33,333 us, the flat 33.3 ms of
//!   the menus and videos.
//! - +0x120530, once its flag is up, is a limiter of its own on
//!   `QueryPerformanceCounter`: it waits until `1000 / trunc(1e6 /
//!   frame_us)` ms have passed since the last frame.
//! - The simulation: +0x2226040 makes the step of it, at most 1/15 s and at
//!   least `1 / rate` (+0x6849844, made at +0x22435de and +0x2241190 from
//!   +0x2241fd0, which reads the same setting). So at 30 every frame
//!   shorter than 33.3 ms still moves game time 33.3 ms.
//!
//! So reporting a 120 Hz display alone changes nothing at 30 (divisor 4,
//! 33,333 us). Here the two loads of the setting (`mov eax, [reg+210h]`)
//! become `mov eax, rate ; nop`, so the title's frame time, interval and
//! own limiter follow the rate asked for, and +0x2241fd0 returns the rate
//! too (1000 for no limit), so the shortest step follows; the setting
//! itself is left as it is. Each site's bytes are compared before anything
//! is written, by their length and BLAKE3 hash (no bytes of the title are
//! kept here). If one site differs, none are changed.
//!
//! Ported from TrustNo1's Darner (`crates/darner-loader/src/frame_rate.rs`,
//! GPL-3.0-or-later), unchanged but for the crate and environment names.

use anyhow::{Context, Result, ensure};
use victory_loader::PreparedImage;

use super::native_1440p::RETAIL_BUILD;

/// A read of the setting to change: its offset in the image, what it is,
/// and the length and BLAKE3 hash (hex) of the bytes there, compared first;
/// the replacement goes at the start.
#[derive(Clone, Copy)]
struct Site {
    at: u32,
    kind: Kind,
    len: usize,
    hash: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// `mov eax, [reg+210h]` before the frame time is made of it: becomes
    /// `mov eax, rate ; nop` (6 bytes).
    Load,
    /// +0x2241fd0, the rate the timers' shortest step is made of (`1 /
    /// rate`, +0x6849844): `cmp dword [rax+210h], 0` becomes `mov eax, rate
    /// ; jmp` to its `vcvtsi2ss` (7 bytes). Left as it was, the timers step at
    /// least 1/30 s however short the frame: at 60 frames a second the game
    /// ran at twice its speed (menus). For no limit, 1000.
    SimRate,
}

/// The three reads (game_scarlett_master.exe 1.0.2.1, image offsets).
const SITES: [Site; 3] = [
    // +0x1e0fb30: mov eax, [rdi+210h] ... mov [+0x98f84ac], eax
    Site {
        at: 0x01e0_fc62,
        kind: Kind::Load,
        len: 56,
        hash: "cd1788fdbef9991dd4f69d96f68c438bd9b739b149e532c4839db140f95ad6e7",
    },
    // +0x22434a0: mov eax, [rsi+210h] ... mov [+0x98f84ac], eax
    Site {
        at: 0x0224_359a,
        kind: Kind::Load,
        len: 58,
        hash: "dbf806417dd47b8d671825844b93516843e04d5c43cc3bc157cd473d9b905e50",
    },
    // +0x2241fd0: cmp dword [rax+210h], 0 ; je ; call ; mov eax, [rax+210h] ; vcvtsi2ss xmm0, xmm0, rax
    Site {
        at: 0x0224_1fdb,
        kind: Kind::SimRate,
        len: 25,
        hash: "8f23569c5501b2bf3c68aab953ce563647a47e6d2c872e4273b51a9d7f2365f1",
    },
];

/// Whether `bytes` are the stock ones whose BLAKE3 hash (hex) is `hash`.
fn same(bytes: &[u8], hash: &str) -> bool {
    blake3::hash(bytes).to_hex().as_str() == hash
}

/// `len` bytes of the image at `rva`, in the file it was prepared from.
fn bytes_at(image: &mut PreparedImage, rva: u32, len: usize) -> Result<&mut [u8]> {
    let offset = image
        .info
        .rva_to_file_offset(rva)
        .context("frame-rate read outside the image")? as usize;
    image
        .bytes
        .get_mut(offset..offset + len)
        .context("incomplete frame-rate read")
}

/// What goes at a site of `kind` for `rate`.
fn replacement(kind: Kind, rate: u32) -> Vec<u8> {
    match kind {
        // mov eax, rate ; nop
        Kind::Load => {
            let r = rate.to_le_bytes();
            vec![0xb8, r[0], r[1], r[2], r[3], 0x90]
        }
        // mov eax, rate ; jmp +13 (to the vcvtsi2ss, 20 bytes on)
        Kind::SimRate => {
            let r = (if rate == 0 { 1000 } else { rate }).to_le_bytes();
            vec![0xb8, r[0], r[1], r[2], r[3], 0xeb, 0x0d]
        }
    }
}

/// The rate the title is told, if it is to be told one: `VICTORY_TITLE_FPS`
/// (`off` leaves the title alone, 0 is its own "no limit"), else the rate
/// that matches our frame clock's interval (`VICTORY_FRAME_INTERVAL_MS`, or
/// `VICTORY_FRAME_INTERVAL_US`).
pub(super) fn rate_asked() -> Option<u32> {
    if let Ok(spec) = std::env::var("VICTORY_TITLE_FPS") {
        let spec = spec.trim();
        if spec.eq_ignore_ascii_case("off") {
            println!("frame rate     the title's own rate is left as it is (VICTORY_TITLE_FPS=off)");
            return None;
        }
        match spec.parse::<u32>() {
            Ok(rate) if rate <= 1000 => return Some(rate),
            _ => {
                println!("frame rate     VICTORY_TITLE_FPS={spec}: expected 0 to 1000, or off; the title is left as it is");
                return None;
            }
        }
    }
    let ms = std::env::var("VICTORY_FRAME_INTERVAL_MS")
        .ok()
        .and_then(|spec| spec.trim().parse::<f64>().ok())
        .filter(|ms| ms.is_finite() && (0.0..=1000.0).contains(ms))
        .or_else(|| {
            std::env::var("VICTORY_FRAME_INTERVAL_US")
                .ok()
                .and_then(|spec| spec.trim().parse::<u64>().ok())
                .filter(|us| (1_000..=1_000_000).contains(us))
                .map(|us| us as f64 / 1000.0)
        });
    Some(match ms? {
        ms if ms <= 0.0 => 0,
        ms => ((1000.0 / ms).round() as u32).clamp(1, 1000),
    })
}

/// Patches `image` so the title runs at `rate` frames a second (0 for its
/// own "no limit"). Every site must match before any byte changes.
pub(super) fn prepare(image: &mut PreparedImage, rate: u32) -> Result<()> {
    ensure!(
        image.original_hash.to_hex().as_str() == RETAIL_BUILD,
        "the title's frame rate is only known for the retail build {RETAIL_BUILD}"
    );
    for site in &SITES {
        ensure!(
            same(bytes_at(image, site.at, site.len)?, site.hash),
            "the title's frame-rate read at +{:#x} is not the stock one",
            site.at
        );
    }
    for site in &SITES {
        let code = replacement(site.kind, rate);
        bytes_at(image, site.at, code.len())?.copy_from_slice(&code);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn retail() -> Option<Vec<u8>> {
        Some(std::fs::read(std::env::var_os("VICTORY_DISPLAY_PROFILE_TEST_IMAGE")?).unwrap())
    }

    /// With the retail executable named by `VICTORY_DISPLAY_PROFILE_TEST_IMAGE`
    /// (not part of the repository): all three reads become the rate asked,
    /// and a second time is refused (their bytes are no longer the stock
    /// ones). Without it, nothing is checked.
    #[test]
    fn tells_the_title_a_new_rate() {
        let Some(bytes) = retail() else { return };
        let mut image = victory_loader::prepare(&bytes).unwrap();
        prepare(&mut image, 60).unwrap();
        assert_eq!(bytes_at(&mut image, SITES[0].at, 6).unwrap().to_vec(), vec![0xb8, 60, 0, 0, 0, 0x90]);
        assert_eq!(bytes_at(&mut image, SITES[1].at, 6).unwrap().to_vec(), vec![0xb8, 60, 0, 0, 0, 0x90]);
        assert_eq!(bytes_at(&mut image, SITES[2].at, 7).unwrap().to_vec(), vec![0xb8, 60, 0, 0, 0, 0xeb, 0x0d]);
        assert!(prepare(&mut image, 120).is_err());
    }

    /// 0 is the title's own "no limit": 1000 on the simulation site.
    #[test]
    fn no_limit_is_1000() {
        let Some(bytes) = retail() else { return };
        let mut image = victory_loader::prepare(&bytes).unwrap();
        prepare(&mut image, 0).unwrap();
        assert_eq!(bytes_at(&mut image, SITES[2].at, 7).unwrap().to_vec(), vec![0xb8, 0xe8, 0x03, 0, 0, 0xeb, 0x0d]);
    }
}
