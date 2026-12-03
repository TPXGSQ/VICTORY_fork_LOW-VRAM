//! Which of the title's own code reads textures the card writes
//! (`VICTORY_READ_WATCH=1`, off by default; a diagnostic that changes nothing
//! the title sees).
//!
//! On the console the CPU sees what the GPU wrote. Here a texture written by
//! a render target or unordered access stays in its host copy, and its title
//! memory keeps whatever it last had, unless its kind is copied back
//! ([`crate::texback`]). When the title's CPU reads such a texture it reads
//! stale memory and nothing says so. That is what made boats sink, rivers push
//! the player about, and -- here -- what makes the water under a boat jump:
//! `VICTORY_TEXTURE_BACK` matches a texture by width, height and format
//! alone, so a session has ~23 textures of the ocean's shape landing, and the
//! physics reads one of them. Guessing which is hopeless; this says it.
//!
//! Each texture the card writes is registered, and every
//! `VICTORY_READ_WATCH_EVERY` frames (30 by default) the pages of its title
//! memory are made no-access. The first touch of a page faults here: the page
//! gets its protection back, and a touch from code outside ours is noted by
//! texture and by the code's place (module and offset). The kind is given as
//! `VICTORY_TEXTURE_BACK` takes it, so a kind found can be added there at
//! once, and the bytes of each texture read are summarised (how many distinct
//! values, the most common, the 32 around the read), which tells memory
//! nothing wrote from data.
//!
//! As in [`crate::texback`]'s reads: pages the guards hold ([`crate::watch`])
//! and the first page of every 64 KiB block are left alone, because the
//! guards take that page's protection for the whole block. Not seen: reads
//! through another view of the same pages, and the kernel's.
//!
//! Ported from Darner (`crates/darner-gpu/src/readwatch.rs`, GPL-3.0-or-later,
//! as this), cut to what this fork needs: no per-texture labels (the kind is
//! enough), and the frame-rate line's report goes to the log instead.

use std::collections::{BTreeMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};

use windows_sys::Win32::Foundation::{EXCEPTION_ACCESS_VIOLATION, NTSTATUS};
use windows_sys::Win32::System::Diagnostics::Debug::{
    AddVectoredExceptionHandler, EXCEPTION_CONTINUE_EXECUTION, EXCEPTION_CONTINUE_SEARCH, EXCEPTION_POINTERS,
};
use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEMORY_BASIC_INFORMATION, PAGE_NOACCESS, VirtualProtect, VirtualQuery,
};

use crate::object::This;

const PAGE: usize = 4096;
/// The guards' block (`crate::watch::PAGE`).
const BLOCK: usize = 64 << 10;

/// How the card writes a texture: bits.
pub(crate) const UAV: u8 = 1;
pub(crate) const TARGET: u8 = 2;

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os("VICTORY_READ_WATCH").is_some_and(|v| v == "1");
        // Said once, when the watch is first asked about, so a run that
        // watches nothing can be told from one whose switch never arrived.
        tracing::warn!(
            on,
            value = ?std::env::var("VICTORY_READ_WATCH").ok(),
            "read watch asked for (VICTORY_READ_WATCH=1)"
        );
        on
    })
}

fn number(name: &str, default: u64) -> u64 {
    std::env::var(name).ok().and_then(|v| v.trim().parse().ok()).unwrap_or(default)
}

fn most_bytes() -> usize {
    static MOST: OnceLock<usize> = OnceLock::new();
    *MOST.get_or_init(|| number("VICTORY_READ_WATCH_MAX_KB", 16 << 10) as usize * 1024)
}

fn every() -> u64 {
    static EVERY: OnceLock<u64> = OnceLock::new();
    *EVERY.get_or_init(|| number("VICTORY_READ_WATCH_EVERY", 30).max(1))
}

/// A texture registered: its title memory, how the card writes it, and the
/// kind `VICTORY_TEXTURE_BACK` would take (width, height, format).
struct Texture {
    at: usize,
    end: usize,
    how: u8,
    kind: (u64, u32, u32),
}

/// Textures registered, by resource object.
static TEXTURES: Mutex<BTreeMap<usize, Texture>> = Mutex::new(BTreeMap::new());

/// How the card writes each resource it has been told about, so
/// [`written_as_target`] can answer for every one of them.
///
/// An open-addressed table of atomics, not a map behind a mutex: this is
/// written for every target of every draw, and the mutex version made the
/// menu stutter before a world was even loaded (2026-12-03 21:35) -- a
/// thousand draws a frame all queuing on one lock, and a `BTreeMap` that only
/// ever grew. A slot is claimed by storing its key; the value is the OR of
/// the write kinds seen. Collisions just overwrite a slot, and the worst that
/// costs is one texture being read as compute-written when it is drawn into,
/// or the reverse.
const WAY_SLOTS: usize = 4096;
static WAY_KEYS: [AtomicU64; WAY_SLOTS] = {
    #[allow(clippy::declare_interior_mutable_const)]
    const ZERO: AtomicU64 = AtomicU64::new(0);
    [ZERO; WAY_SLOTS]
};
static WAY_HOWS: [AtomicU64; WAY_SLOTS] = {
    #[allow(clippy::declare_interior_mutable_const)]
    const ZERO: AtomicU64 = AtomicU64::new(0);
    [ZERO; WAY_SLOTS]
};

/// Records that `resource` is written as `how` (the bits of [`UAV`] and
/// [`TARGET`]).
fn note_way(resource: usize, how: u8) -> bool {
    let mut at = (resource >> 4) % WAY_SLOTS;
    for _ in 0..8 {
        let key = WAY_KEYS[at].load(Ordering::Relaxed);
        if key == 0 {
            if WAY_KEYS[at]
                .compare_exchange(0, resource as u64 | 1, Ordering::Relaxed, Ordering::Relaxed)
                .is_ok()
            {
                WAY_HOWS[at].fetch_or(u64::from(how), Ordering::Relaxed);
                return true;
            }
            continue;
        }
        if key == resource as u64 | 1 {
            WAY_HOWS[at].fetch_or(u64::from(how), Ordering::Relaxed);
            return true;
        }
        at = (at + 1) % WAY_SLOTS;
    }
    false
}

/// Whether `resource` was recorded as a render target. See [`note_way`] for
/// what a collision can cost.
fn way_is_target(resource: usize) -> bool {
    let mut at = (resource >> 4) % WAY_SLOTS;
    for _ in 0..8 {
        let key = WAY_KEYS[at].load(Ordering::Relaxed);
        if key == 0 {
            return false;
        }
        if key == resource as u64 | 1 {
            return WAY_HOWS[at].load(Ordering::Relaxed) & u64::from(TARGET) != 0;
        }
        at = (at + 1) % WAY_SLOTS;
    }
    false
}

/// Runs of pages made no-access, by first page: the end page, the protection
/// they had, the title address of the texture they belong to.
static KEPT: Mutex<BTreeMap<usize, (usize, u32, usize)>> = Mutex::new(BTreeMap::new());

/// Touches by code outside ours: (texture address, code address, written) to
/// (count, offset into the texture of the first, frame of the first).
static HITS: Mutex<BTreeMap<(usize, usize, bool), (u64, usize, u64)>> = Mutex::new(BTreeMap::new());

static NEXT: AtomicU64 = AtomicU64::new(0);

/// Since the last report: pages made no-access, touched by other code,
/// touched by ours, lost (their protection changed by something else).
static COUNTS: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

fn lock<T>(m: &'static Mutex<T>) -> MutexGuard<'static, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// What a query says of the pages from `at`: the protection, and the bytes
/// from `at` that have it; none if they are not committed.
fn query(at: usize) -> Option<(u32, usize)> {
    // SAFETY: plain data filled in by the query.
    let mut info: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: a valid out pointer of the right size.
    let got = unsafe { VirtualQuery(at as *const _, &mut info, size_of_val(&info)) };
    if got == 0 || info.State != MEM_COMMIT {
        return None;
    }
    Some((info.Protect, info.BaseAddress as usize + info.RegionSize - at))
}

/// A draw or dispatch writes texture `resource` on the card, as `how`.
pub(crate) fn written(resource: This, how: u8) {
    if resource.is_null() {
        return;
    }
    // How the card writes it is recorded whether or not the watch is on:
    // `written_as_target` -- which `crate::texback::wanted` asks to tell the
    // inland water surface drawn into from textures of the same shape that
    // compute writes -- must answer the same in a run without the watch as in
    // one with it. Lock-free, because this runs for every target of every
    // draw (see `note_way`).
    note_way(resource as usize, how);
    if !on() {
        return;
    }
    // Kinds copied back after a compute write are seen by the title already:
    // what lands there is this fork's own doing, not the title's read of
    // stale memory, so watching them says nothing.
    //
    // Exception: an inland kind that is NOT yet copied back, because nothing
    // has been caught reading it. Watching it is the only way to catch that
    // read -- `crate::texback::wanted` gates those kinds on it, so skipping
    // them here would keep the gate shut for ever. (`would_want` asks the
    // kinds alone, without the read filter.)
    if how == UAV && crate::texback::would_want(resource) && crate::texback::wanted(resource) {
        return;
    }
    let key = resource as usize;
    {
        let mut textures = lock(&TEXTURES);
        if let Some(t) = textures.get_mut(&key) {
            t.how |= how;
        } else {
            // Counted, not logged each: a run whose hooks never fire and one
            // whose textures all fall out here look alike in the log.
            SEEN_TOTAL.fetch_add(1, Ordering::Relaxed);
            // Asked of every resource the card writes, not only of a 2D
            // texture this fork would call water: what the title's CPU reads
            // of the water need not be one of the kinds being copied back,
            // and that is the whole point of looking. A resource with no
            // title address has nothing to watch and is counted as such.
            let Some((width, height, format)) = crate::resource::kind_any(resource) else {
                NO_KIND.fetch_add(1, Ordering::Relaxed);
                return;
            };
            let kind = (width, height, format);
            let Some((at, size)) = crate::resource::title_texture_any(resource) else {
                NO_LAYOUT.fetch_add(1, Ordering::Relaxed);
                return;
            };
            if at == 0 {
                NOWHERE.fetch_add(1, Ordering::Relaxed);
                return;
            }
            if size == 0 || size > most_bytes() {
                // Remembered as nothing to watch, so it is not looked at again.
                TOO_BIG.fetch_add(1, Ordering::Relaxed);
                textures.insert(key, Texture { at, end: at, how, kind });
                return;
            }
            let end = at + size;
            tracing::warn!(
                kind = format_args!("{}x{}f{}", kind.0, kind.1, kind.2),
                how = how_text(how),
                at = format_args!("{at:#x}"),
                bytes = size,
                back = crate::texback::wanted(resource),
                "a texture the card writes is watched for reads by the title (VICTORY_READ_WATCH)"
            );
            textures.insert(key, Texture { at, end, how, kind });
            install();
            arm(at, end, at);
        }
    }
    let now = crate::frame::current();
    let next = NEXT.load(Ordering::Relaxed);
    if now >= next && NEXT.compare_exchange(next, now + every(), Ordering::Relaxed, Ordering::Relaxed).is_ok() {
        let spans: Vec<(usize, usize)> = lock(&TEXTURES).values().filter(|t| t.end > t.at).map(|t| (t.at, t.end)).collect();
        for (at, end) in spans {
            arm(at, end, at);
        }
    }
}

fn how_text(how: u8) -> String {
    let mut s = Vec::new();
    if how & UAV != 0 {
        s.push("unordered access");
    }
    if how & TARGET != 0 {
        s.push("render target");
    }
    s.join(" + ")
}

/// Whether the card has been seen drawing into `resource` as a render target
/// (a clear counts). [`crate::texback::wanted`] uses it to tell the inland
/// water surface -- drawn into -- from textures of the same shape that
/// compute writes for other uses; the watch named exactly that difference on
/// 2026-12-03.
///
/// False when the watch is off: then `how` is never filled, and the caller's
/// kind match stands, which is how the fork behaved before this filter.
pub(crate) fn written_as_target(resource: This) -> bool {
    way_is_target(resource as usize)
}

/// Makes the pages of `[at, end)` no-access, but for the first page of each
/// block, blocks the guards hold, and pages no-access already.
fn arm(at: usize, end: usize, texture: usize) {
    let mut kept = lock(&KEPT);
    let mut page = at.div_ceil(PAGE);
    let last = end / PAGE;
    while page < last {
        let block = page * PAGE / BLOCK;
        if (page * PAGE).is_multiple_of(BLOCK) {
            page += 1;
            continue;
        }
        let block_end = ((block + 1) * BLOCK / PAGE).min(last);
        if crate::watch::guarded(block * BLOCK, (block + 1) * BLOCK) {
            page = block_end;
            continue;
        }
        let Some((old, len)) = query(page * PAGE) else {
            page = block_end;
            continue;
        };
        let run_end = (page + len / PAGE).min(block_end).max(page + 1);
        let n = run_end - page;
        let mut was = 0;
        // SAFETY: committed pages of title memory; the handler below gives
        // each its protection back when it is touched.
        if old != PAGE_NOACCESS
            && unsafe { VirtualProtect((page * PAGE) as *const _, n * PAGE, PAGE_NOACCESS, &mut was) } != 0
        {
            kept.insert(page, (run_end, old, texture));
            COUNTS[0].fetch_add(n as u64, Ordering::Relaxed);
        }
        page = run_end;
    }
}

/// The run of `kept` holding `page`, taken out, the pages around `page`
/// put back: the protection the page had and its texture.
fn take(kept: &mut BTreeMap<usize, (usize, u32, usize)>, page: usize) -> Option<(u32, usize)> {
    let (&first, &(end, old, texture)) = kept.range(..=page).next_back()?;
    if end <= page {
        return None;
    }
    kept.remove(&first);
    if first < page {
        kept.insert(first, (page, old, texture));
    }
    if page + 1 < end {
        kept.insert(page + 1, (end, old, texture));
    }
    Some((old, texture))
}

/// Gives the kept pages of `[at, at + len)` their protection back and forgets
/// them (memory released or mapped again).
fn disarm(at: usize, len: usize) {
    let (first, last) = (at / PAGE, (at + len).div_ceil(PAGE));
    let mut kept = lock(&KEPT);
    let runs: Vec<(usize, usize, u32, usize)> = kept
        .range(..last)
        .filter(|(_, (end, _, _))| *end > first)
        .map(|(&s, &(e, o, t))| (s, e, o, t))
        .collect();
    for (s, e, old, texture) in runs {
        kept.remove(&s);
        let (from, to) = (s.max(first), e.min(last));
        if s < from {
            kept.insert(s, (from, old, texture));
        }
        if to < e {
            kept.insert(to, (e, old, texture));
        }
        let mut page = from;
        while page < to {
            let Some((now, len)) = query(page * PAGE) else { break };
            let n = (len / PAGE).max(1).min(to - page);
            if now == PAGE_NOACCESS {
                let mut was = 0;
                // SAFETY: pages of ours made no-access, given back what they had.
                unsafe { VirtualProtect((page * PAGE) as *const _, n * PAGE, old, &mut was) };
            }
            page += n;
        }
    }
}

/// Texture `resource` is no more.
pub(crate) fn released(resource: usize) {
    if !on() {
        return;
    }
    let Some(t) = lock(&TEXTURES).remove(&resource) else { return };
    if t.end > t.at {
        disarm(t.at, t.end - t.at);
    }
}

/// Title memory `[at, at + len)` was mapped or unmapped: its protection is
/// the runtime's again.
pub(crate) fn remapped(at: usize, len: usize) {
    if !on() {
        return;
    }
    let (first, last) = (at / PAGE, (at + len).div_ceil(PAGE));
    let mut kept = lock(&KEPT);
    let runs: Vec<usize> = kept.range(..last).filter(|(_, (end, _, _))| *end > first).map(|(&s, _)| s).collect();
    for s in runs {
        let (e, old, texture) = kept.remove(&s).unwrap_or_default();
        if s < first {
            kept.insert(s, (first, old, texture));
        }
        if last < e {
            kept.insert(last, (e, old, texture));
        }
    }
}

/// Where our own code lies: from, to.
fn ours() -> (usize, usize) {
    static OURS: OnceLock<(usize, usize)> = OnceLock::new();
    *OURS.get_or_init(|| module_of(ours as fn() -> (usize, usize) as usize).map_or((0, 0), |(base, size, _)| (base, base + size)))
}

/// The module holding `at`: its base, size and file name.
fn module_of(at: usize) -> Option<(usize, usize, String)> {
    use windows_sys::Win32::System::LibraryLoader::{
        GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, GetModuleFileNameW,
        GetModuleHandleExW,
    };
    const FLAGS: u32 = GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
    let mut module = std::ptr::null_mut();
    // SAFETY: any address, and room for the answer.
    if unsafe { GetModuleHandleExW(FLAGS, at as *const u16, &mut module) } == 0 {
        return None;
    }
    let base = module as usize;
    // SAFETY: a loaded image's headers: e_lfanew at 0x3c, and in the optional
    // header (24 bytes after the signature) SizeOfImage at 56.
    let size = unsafe {
        let nt = base + std::ptr::read_unaligned((base + 0x3c) as *const u32) as usize;
        std::ptr::read_unaligned((nt + 24 + 56) as *const u32) as usize
    };
    let mut name = [0u16; 260];
    // SAFETY: a loaded module and a buffer of that many characters.
    let n = unsafe { GetModuleFileNameW(module, name.as_mut_ptr(), name.len() as u32) } as usize;
    let path = String::from_utf16_lossy(&name[..n.min(name.len())]);
    let file = path.rsplit(['\\', '/']).next().unwrap_or("?").to_string();
    Some((base, size, file))
}

fn install() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        ours();
        // SAFETY: the handler only looks at the pages kept here.
        unsafe { AddVectoredExceptionHandler(1, Some(on_fault)) };
    });
}

unsafe extern "system" fn on_fault(info: *mut EXCEPTION_POINTERS) -> i32 {
    // SAFETY: the system passes the exception being dispatched.
    let r = unsafe { &*(*info).ExceptionRecord };
    if r.ExceptionCode != EXCEPTION_ACCESS_VIOLATION as NTSTATUS || r.NumberParameters < 2 {
        return EXCEPTION_CONTINUE_SEARCH;
    }
    let (write, at) = (r.ExceptionInformation[0] == 1, r.ExceptionInformation[1]);
    let page = at / PAGE;
    let mut kept = lock(&KEPT);
    let Some((old, texture)) = take(&mut kept, page) else {
        drop(kept);
        // Not ours, or another thread opened it first: a read goes on if it
        // can now; anything else is for the other handlers.
        let readable = query(at).is_some_and(|q| q.0 != PAGE_NOACCESS);
        return if !write && readable { EXCEPTION_CONTINUE_EXECUTION } else { EXCEPTION_CONTINUE_SEARCH };
    };
    let still = query(page * PAGE).is_some_and(|q| q.0 == PAGE_NOACCESS);
    let mut was = 0;
    // SAFETY: a page of title memory we made no-access, given back what it had.
    let opened = still && unsafe { VirtualProtect((page * PAGE) as *const _, PAGE, old, &mut was) } != 0;
    drop(kept);
    if !opened {
        COUNTS[3].fetch_add(1, Ordering::Relaxed);
        return EXCEPTION_CONTINUE_SEARCH;
    }
    let code = r.ExceptionAddress as usize;
    let (from, to) = ours();
    if (from..to).contains(&code) {
        COUNTS[2].fetch_add(1, Ordering::Relaxed);
    } else {
        COUNTS[1].fetch_add(1, Ordering::Relaxed);
        let frame = crate::frame::current();
        lock(&HITS).entry((texture, code, write)).or_insert((0, at.saturating_sub(texture), frame)).0 += 1;
        // A read of this texture by the title's own code is what licenses its
        // kind to be copied back (`crate::texback::wanted`): the kind alone
        // matches textures the title makes for other uses, and writing water
        // into those is what threw a boat. Only reads: a write by the title
        // says nothing about the CPU sampling it.
        if !write {
            crate::texback::note_read(texture);
        }
    }
    EXCEPTION_CONTINUE_EXECUTION
}

/// The report: counts, each pair of texture and code place seen for the first
/// time, and what the bytes of each read texture hold.
pub(crate) fn log() {
    if !on() {
        return;
    }
    static SEEN: OnceLock<Mutex<HashSet<(usize, usize, bool)>>> = OnceLock::new();
    let c: Vec<u64> = COUNTS.iter().map(|c| c.swap(0, Ordering::Relaxed)).collect();
    let hits: Vec<((usize, usize, bool), (u64, usize, u64))> = std::mem::take(&mut *lock(&HITS)).into_iter().collect();
    let kinds: BTreeMap<usize, (u8, (u64, u32, u32))> =
        lock(&TEXTURES).values().filter(|t| t.end > t.at).map(|t| (t.at, (t.how, t.kind))).collect();
    let mut seen = SEEN.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    let mut modules: BTreeMap<usize, Option<(usize, usize, String)>> = BTreeMap::new();
    let mut read_at: BTreeMap<usize, usize> = BTreeMap::new();
    for ((texture, code, write), (n, offset, frame)) in hits {
        if !write {
            read_at.entry(texture).or_insert(offset);
        }
        let module = modules.entry(code).or_insert_with(|| module_of(code)).clone();
        let place = module.map_or(format!("{code:#x}"), |(base, _, file)| format!("{file}+{:#x}", code - base));
        if seen.insert((texture, code, write)) {
            let kind = kinds.get(&texture).map_or("?".to_string(), |(_, k)| format!("{}x{}f{}", k.0, k.1, k.2));
            tracing::warn!(
                kind = %kind,
                at = format_args!("{texture:#x}"),
                code = %place,
                access = if write { "write" } else { "read" },
                offset = format_args!("{offset:#x}"),
                frame,
                n,
                "the title touched a texture the card writes (VICTORY_READ_WATCH)"
            );
        }
    }
    drop(seen);
    // What the title found there: the bytes of each texture its code read, as
    // they are now (our reads open the pages they touch).
    for (at, offset) in read_at {
        let Some((how, kind)) = kinds.get(&at) else { continue };
        let Some(size) = lock(&TEXTURES).values().find(|t| t.at == at && t.end > t.at).map(|t| t.end - t.at) else {
            continue;
        };
        // SAFETY: title memory of a live texture we watch; pages we made
        // no-access are opened by the handler as they are read.
        let bytes = unsafe { std::slice::from_raw_parts(at as *const u8, size) };
        let mut counts = [0u32; 256];
        for &b in bytes {
            counts[b as usize] += 1;
        }
        let distinct = counts.iter().filter(|&&n| n != 0).count();
        let min = counts.iter().position(|&n| n != 0).unwrap_or(0);
        let max = counts.iter().rposition(|&n| n != 0).unwrap_or(0);
        let mean = bytes.iter().map(|&b| b as u64).sum::<u64>() as f64 / bytes.len().max(1) as f64;
        let mut common: Vec<(u32, usize)> = counts.iter().enumerate().filter(|(_, n)| **n != 0).map(|(v, n)| (*n, v)).collect();
        common.sort_by_key(|c| std::cmp::Reverse(c.0));
        let common: Vec<String> = common.iter().take(6).map(|(n, v)| format!("{v}:{n}")).collect();
        let near = offset.saturating_sub(8).min(bytes.len().saturating_sub(32));
        let around: Vec<String> = bytes[near..(near + 32).min(bytes.len())].iter().map(|b| format!("{b:02x}")).collect();
        tracing::warn!(
            kind = format_args!("{}x{}f{}", kind.0, kind.1, kind.2),
            how = how_text(*how),
            at = format_args!("{at:#x}"),
            bytes = size,
            distinct,
            min,
            max,
            mean = format_args!("{mean:.1}"),
            most = %common.join(" "),
            around_read = %around.join(""),
            read_offset = format_args!("{offset:#x}"),
            "bytes of a texture the title reads (VICTORY_READ_WATCH)"
        );
    }
    tracing::warn!(
        pages_armed = c[0],
        touched_by_title = c[1],
        touched_by_ours = c[2],
        lost = c[3],
        watched = kinds.len(),
        asked = ASKED.load(Ordering::Relaxed),
        seen = SEEN_TOTAL.load(Ordering::Relaxed),
        called = CALLED.load(Ordering::Relaxed),
        not_on = NOT_ON.load(Ordering::Relaxed),
        no_kind = NO_KIND.load(Ordering::Relaxed),
        no_layout = NO_LAYOUT.load(Ordering::Relaxed),
        nowhere = NOWHERE.load(Ordering::Relaxed),
        too_big = TOO_BIG.load(Ordering::Relaxed),
        "read watch (VICTORY_READ_WATCH=1): since the last report"
    );
}

/// How many textures were asked about, and how many fell out for having no
/// title address or being too big to watch: a report of zero watched with a
/// non-zero `asked` says the hooks fire and the shapes are refused.
static ASKED: AtomicU64 = AtomicU64::new(0);
static SEEN_TOTAL: AtomicU64 = AtomicU64::new(0);
static NO_KIND: AtomicU64 = AtomicU64::new(0);
static NO_LAYOUT: AtomicU64 = AtomicU64::new(0);
static NOWHERE: AtomicU64 = AtomicU64::new(0);
static TOO_BIG: AtomicU64 = AtomicU64::new(0);

/// Called with the switch off as well: a run where `written` never ran and
/// one where it ran with the watch off look alike otherwise.
pub(crate) fn counted() -> (u64, u64) {
    (CALLED.load(Ordering::Relaxed), NOT_ON.load(Ordering::Relaxed))
}

static CALLED: AtomicU64 = AtomicU64::new(0);
static NOT_ON: AtomicU64 = AtomicU64::new(0);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_split_at_a_touched_page_keeps_both_sides() {
        let mut kept = BTreeMap::new();
        kept.insert(10, (20, 4, 0x1000));
        assert_eq!(take(&mut kept, 15), Some((4, 0x1000)));
        assert_eq!(kept.get(&10), Some(&(15, 4, 0x1000)));
        assert_eq!(kept.get(&16), Some(&(20, 4, 0x1000)));
        assert_eq!(take(&mut kept, 15), None);
        assert_eq!(take(&mut kept, 10), Some((4, 0x1000)));
        assert_eq!(kept.get(&11), Some(&(15, 4, 0x1000)));
        assert_eq!(take(&mut kept, 19), Some((4, 0x1000)));
        assert_eq!(kept.get(&16), Some(&(19, 4, 0x1000)));
        assert_eq!(take(&mut kept, 25), None);
    }
}
