//! Textures shaders write that the title's own code then reads on the CPU.
//! On the console the CPU and the GPU share memory, so what a compute pass
//! stores into a texture is in title memory for the CPU to read. Here it stays
//! in the texture's host copy. The title's ocean is one: its wave passes write
//! a 256x256 height map (R32_FLOAT) and a displacement map (R32G32_FLOAT), and
//! its CPU code samples both, which is what boats float on; it read memory
//! nothing had written (run rw1, `VICTORY_READ_WATCH=1`: about 30 places in
//! the title read those two kinds), and boats sank.
//!
//! For textures of the kinds in `VICTORY_TEXTURE_BACK` (comma-separated
//! `<width>x<height>f<format>`; unset or `1`: the four water formats found by
//! the upstream trace, and the five inland-water ones below; `0`: none), a
//! list in which shaders write one copies it into a read-back buffer of ours
//! when it closes, and once the list has run the texels are tiled into the
//! texture's title memory in the console's layout, as the console's GPU would
//! have left them.
//!
//! Inland water is the same, through a render target as well: a 256x256
//! R8_UNORM target around the player (128 where the water is calm), read
//! about ten times a second, and, when the player enters a river, twelve
//! lookup tables compute passes write (2048x128 and 4096x64 R8_UINT, 4096x64
//! R16_UINT). Without them rivers and pools push the player and vehicles out
//! like a strong current -- while swimming and while a boat is under way,
//! which is where the jumping is seen. Ported from Darner
//! (`crates/darner-gpu/src/texback.rs`, GPL-3.0-or-later, as this).
//!
//! shortcut: by kind, not by texture: textures of those kinds the title never
//! reads are copied back too (about a megabyte per such list). The copy shows
//! what the list's last write left; a title read in between sees the frame
//! before, as it would before the console's GPU has run.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};

use windows::Win32::Graphics::Direct3D12::*;

use crate::object::This;

/// The kinds copied back: (width, height, format).
fn kinds() -> &'static [(u64, u32, u32)] {
    static KINDS: OnceLock<Vec<(u64, u32, u32)>> = OnceLock::new();
    KINDS.get_or_init(|| {
        // The ocean's four (heights and displacement), which the fork has
        // landed and checked: 171 landings in one session, values in
        // ±0.06 with no NaN.
        //
        // Darner also copies back five inland-water kinds (256x256 R8_UNORM
        // around the player, and four river lookup tables). They are NOT on
        // by default here: this fork matches a kind by width, height and
        // format alone, with no way to tell the water surface from any other
        // 256x256 one-channel texture the title draws (masks, lookup tables,
        // decals). Copying those back over what the host drew put square
        // patches in the buildings and cost the frame rate. Turn them on
        // with `VICTORY_TEXTURE_BACK_INLAND=1` when a trace can name the
        // water's own textures.
        const OCEAN: &str = "256x256f41,256x256f16,64x64f16,128x128f36";
        // The rivers' lookup tables, and NOT the 256x256 R8 surface.
        //
        // That surface is the one thing the two runs of 2026-12-03 differ in,
        // and it is the wrong way round: the run whose far NPC boats floated
        // right (21:25) landed eight inland textures and every one of them
        // was a lookup table -- no 256x256 R8 at all; the run whose boats
        // were thrown (22:07) landed that surface 88 times and every one was
        // 100% zero. A surface of zeros says "no water here", the river
        // physics takes it at its word and a moored hull is pushed off the
        // bottom: thrown to the sky at distance, twitching in place up close.
        //
        // So the tables are copied back and the surface is left exactly as
        // the title wrote it. This fork cannot get a real copy of that
        // surface anyway -- 88 of 88 landings empty -- so copying it can only
        // ever write zeros over the title's own bytes.
        const INLAND: &str = ",64x64f50,2048x128f62,4096x64f62,4096x64f57";
        let default = if inland() { format!("{OCEAN}{INLAND}") } else { OCEAN.to_owned() };
        let list = match std::env::var("VICTORY_TEXTURE_BACK").as_deref() {
            Ok("1") | Err(_) => default,
            Ok(spec) => spec.to_owned(),
        };
        let kinds: Vec<(u64, u32, u32)> = list
            .split(',')
            .filter_map(|k| {
                let (size, format) = k.trim().split_once('f')?;
                let (w, h) = size.split_once('x')?;
                Some((w.parse().ok()?, h.parse().ok()?, format.parse().ok()?))
            })
            .collect();
        if !kinds.is_empty() {
            tracing::info!(?kinds, "textures of these kinds that shaders write are copied back into title memory (VICTORY_TEXTURE_BACK)");
        }
        kinds
    })
}

/// Whether the inland-water kinds are copied back too
/// (`VICTORY_TEXTURE_BACK_INLAND=1`, off by default; see [`kinds`]).
fn inland() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_TEXTURE_BACK_INLAND").is_some_and(|v| v == "1"))
}

/// Whether a draw into a render target of a copied-back kind is copied back
/// too (`VICTORY_TEXTURE_BACK_TARGETS=1`, off by default; as Darner's
/// `DARNER_TEXTURE_BACK_TARGETS`, which is on there).
///
/// The inland water's surface around the player is written that way, not by
/// a compute pass, so only that needs it. Here it is off unless asked for:
/// the ocean's four kinds are written by compute passes, so for them this
/// adds a check at every render-target bind and nothing else, and a target
/// copied back hands the title texels the host may have drawn fresher.
pub(crate) fn back_targets() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_TEXTURE_BACK_TARGETS").is_some_and(|v| v == "1"))
}

/// Whether title texture `resource` is of a kind copied back.
///
/// Everything here hangs on one rule: a texture is copied back only if its
/// shape is in [`kinds`]. That check used to be skipped for anything not of an
/// inland shape, and on 2026-12-03 22:27 that copied back every texture the
/// card wrote -- 640x360 UI targets, 320x180 views, 480x270, all of them
/// mapped and tiled again every frame, and the world's frame rate went to
/// nothing while the menu stayed fine.
///
/// The inland shapes then get a second test, because the title makes textures
/// of those shapes for uses that are not water. What the two runs that day
/// showed, which is also why the 256x256 R8 surface is no longer listed:
///
/// - 21:25, the run whose far NPC boats floated right: eight inland landings,
///   every one a lookup table (2048x128f62, 4096x64f62), no R8 surface at all.
/// - 22:07, the run whose boats were thrown to the sky at distance and shook
///   in place up close: that surface landed 88 times, every one 100% zero. A
///   surface of zeros says "no water here"; the river physics believes it and
///   the hull is pushed off the bottom.
///
/// This fork never gets a real copy of that surface -- 88 of 88 landings came
/// back empty -- so copying it can only write zeros over the title's own
/// bytes. It stays out of `kinds` for that reason, and the shapes that remain
/// are the ones that land with real content.
pub(crate) fn wanted(resource: This) -> bool {
    let kinds = kinds();
    if kinds.is_empty() {
        return false;
    }
    let Some(kind) = crate::resource::texture_kind(resource) else { return false };
    if !kinds.contains(&kind) {
        return false;
    }
    if !is_inland(kind) {
        return true;
    }
    let Some((at, _)) = crate::resource::title_texture_any(resource) else { return false };
    crate::readwatch::written_as_target(resource) || read_seen(at)
}

/// Whether a draw into `resource` should be copied back: only the 256x256 R8
/// surface, and only while that shape is listed in [`kinds`].
///
/// The ocean's kinds reach the copy back through unordered access; treating a
/// render target of those shapes as water put the menu in a stutter before a
/// world was loaded (2026-12-03 21:43), because the menu makes 256x256
/// R32_FLOAT targets of its own.
pub(crate) fn target_backed(resource: This) -> bool {
    let kind = crate::resource::texture_kind(resource);
    let Some(kind) = kind else { return false };
    // The list is asked as well: with the R8 surface out of `VICTORY_TEXTURE_BACK`
    // this has to answer no, or a draw into it would still queue a copy and
    // the surface would land zeros -- which is the thing that threw the boats.
    kind == (256, 256, 61) && kinds().contains(&kind)
}

/// Whether `kind` is one of the inland-water kinds: the shapes the title
/// makes both for water and for other uses, so that the write path has to
/// tell them apart.
fn is_inland(kind: (u64, u32, u32)) -> bool {
    matches!(
        kind,
        (256, 256, 61) | (64, 64, 50) | (2048, 128, 62) | (4096, 64, 62) | (4096, 64, 57)
    )
}

/// Whether `resource` is of a kind in the copy-back list, without the
/// address filter [`wanted`] applies to the inland kinds. [`crate::readwatch`]
/// uses it to tell "already copied back, nothing to learn" from "inland, not
/// yet licensed, watch it".
pub(crate) fn would_want(resource: This) -> bool {
    crate::resource::texture_kind(resource).is_some_and(|k| kinds().contains(&k))
}


/// Whether `kind` is one whose shape the title uses for something else too,
/// so that it needs the drawn-into or seen-read test rather than a plain
/// match.
///

/// `VICTORY_TEXTURE_BACK_TRUST_KIND=1`: copy back every texture of an inland
/// kind, watched or not (the behaviour before the address filter).
fn trust_kind() -> bool {
    static TRUST: OnceLock<bool> = OnceLock::new();
    *TRUST.get_or_init(|| std::env::var_os("VICTORY_TEXTURE_BACK_TRUST_KIND").is_some_and(|v| v == "1"))
}

/// Title addresses the read watch has caught the title's own code reading,
/// for [`wanted`] to filter the inland kinds by.
///
/// Filled by [`crate::readwatch::log`] from what it saw fault on the pages it
/// armed, so it is a record of the title actually reading that memory, not a
/// guess from a shape.
static READ_SEEN: Mutex<Vec<usize>> = Mutex::new(Vec::new());

/// The title's code read title memory at `at`: remember it, if it is new.
pub(crate) fn note_read(at: usize) {
    let mut seen = READ_SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if !seen.contains(&at) {
        seen.push(at);
        // WARN: this is what the inland copy-back is gated on, so a run whose
        // rivers behave has to show it was let through here.
        tracing::warn!(
            at = format_args!("{at:#x}"),
            "the title read a texture the card writes: its kind is copied back now (VICTORY_TEXTURE_BACK)"
        );
    }
}

/// Whether the title's code has been seen reading title memory at `at`.
fn read_seen(at: usize) -> bool {
    READ_SEEN.lock().unwrap_or_else(|e| e.into_inner()).contains(&at)
}

/// A small reserve of read-back buffers, filled by [`land`] and spent by
/// [`record`] when the card has no memory left for a fresh one (the 4 GB
/// card's `read-back buffer` allocations have failed under pressure, and a
/// list whose height map has no buffer leaves the title's physics reading
/// the height of the last landing, so the waves jump in and out of step
/// with the surface and boats capsize). The water kinds are tiny (the
/// biggest is 256 KiB), so four slots cover every kind.
///
/// Safety: a buffer comes back to the reserve only after the list that
/// copied into it has run and its texels are tiled out. The next copy into
/// it is recorded into a later list, so the copies run in queue order. The
/// CPU maps it only after its own list ran; a landing that is late past the
/// next list's run reads the newer texels, which is the one-frame staleness
/// the module already documents -- never worse than the skip it replaces.
static RESERVE: Mutex<Vec<(u64, ID3D12Resource)>> = Mutex::new(Vec::new());
const RESERVE_MAX: usize = 4;

fn take_reserve(total: u64) -> Option<ID3D12Resource> {
    let mut reserve = RESERVE.lock().unwrap_or_else(|e| e.into_inner());
    // The smallest buffer that still fits, so the big ones stay for the
    // big kinds.
    let at = reserve.iter().enumerate().filter(|(_, (size, _))| *size >= total).min_by_key(|(_, (size, _))| *size).map(|(at, _)| at)?;
    let (_, buffer) = reserve.swap_remove(at);
    Some(buffer)
}

fn give_reserve(buffer: &ID3D12Resource, width: u64) {
    let mut reserve = RESERVE.lock().unwrap_or_else(|e| e.into_inner());
    if reserve.len() >= RESERVE_MAX
        && let Some(at) = reserve.iter().enumerate().min_by_key(|(_, (size, _))| *size).map(|(at, _)| at)
    {
        reserve.swap_remove(at);
    }
    if reserve.len() < RESERVE_MAX {
        reserve.push((width, buffer.clone()));
    }
}

/// An outstanding write to a specific allocation. Mapping and resource
/// changes invalidate only the writes that could touch the replaced memory.
struct Ticket {
    owner: usize,
    at: usize,
    end: usize,
    valid: AtomicBool,
}

static TICKETS: Mutex<Vec<Weak<Ticket>>> = Mutex::new(Vec::new());
static TRACKING: AtomicBool = AtomicBool::new(false);

fn track(owner: usize, at: usize, end: usize) -> Arc<Ticket> {
    let ticket = Arc::new(Ticket { owner, at, end, valid: AtomicBool::new(true) });
    let mut tickets = TICKETS.lock().unwrap_or_else(|e| e.into_inner());
    tickets.retain(|weak| weak.strong_count() != 0);
    tickets.push(Arc::downgrade(&ticket));
    TRACKING.store(true, Ordering::Relaxed);
    ticket
}

fn invalidate(matches: impl Fn(&Ticket) -> bool) {
    if !TRACKING.load(Ordering::Relaxed) {
        return;
    }
    TICKETS.lock().unwrap_or_else(|e| e.into_inner()).retain(|weak| {
        let Some(ticket) = weak.upgrade() else { return false };
        if matches(&ticket) {
            ticket.valid.store(false, Ordering::Release);
        }
        true
    });
}

pub(crate) fn released(owner: usize) {
    invalidate(|ticket| ticket.owner == owner);
}

pub(crate) fn replaced(at: usize) {
    invalidate(|ticket| ticket.at == at);
}

pub(crate) fn remapped(at: usize, len: usize) {
    let end = at.saturating_add(len);
    invalidate(|ticket| at < ticket.end && ticket.at < end);
}

pub(crate) struct Target {
    pub(crate) copy: Arc<crate::resource::HostTexture>,
    layout: victory_formats::texture::Layout,
    ticket: Arc<Ticket>,
}

impl Target {
    pub(crate) fn new(resource: This) -> Option<Self> {
        // Keep the host copy independently of the title's resource lifetime.
        let copy = crate::resource::host_copy(resource)?;
        let _mapping = crate::watch::title_memory_reading();
        let (layout, at, size) = crate::resource::title_texture(resource)?;
        let end = at.checked_add(size).filter(|&end| at != 0 && end > at)?;
        let ticket = track(resource as usize, at, end);
        Some(Self { copy, layout, ticket })
    }

    pub(crate) fn owner(&self) -> usize { self.ticket.owner }
}

/// The readback resources and the allocation the pixels belong to.
pub(crate) struct Back {
    buffer: ID3D12Resource,
    /// The buffer's width in bytes, for the reserve.
    width: u64,
    /// The texture's (width, height, DXGI format), to say which kind failed.
    kind: (u32, u32, i32),
    footprints: Vec<D3D12_PLACED_SUBRESOURCE_FOOTPRINT>,
    rows: Vec<u32>,
    mips: u32,
    layout: victory_formats::texture::Layout,
    ticket: Arc<Ticket>,
}

impl Back {
    pub(crate) fn range(&self) -> (usize, usize) {
        (self.ticket.at, self.ticket.end)
    }
}

/// Records a host copy from a texture already in COPY_SOURCE.
pub(crate) fn record(list: &ID3D12GraphicsCommandList, target: Target) -> Option<Back> {
    if !target.ticket.valid.load(Ordering::Acquire) {
        return None;
    }
    let host = crate::host::host()?;
    let texture = &target.copy.texture;
    // SAFETY: a live texture kept through the command list's state tracking.
    let desc = unsafe { texture.GetDesc() };
    let mips = u32::from(desc.MipLevels.max(1));
    let subresources = mips * u32::from(desc.DepthOrArraySize.max(1));
    let n = subresources as usize;
    let mut footprints = vec![D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default(); n];
    let mut rows = vec![0u32; n];
    let mut total = 0u64;
    // SAFETY: out arrays of `n` entries.
    unsafe {
        host.device.GetCopyableFootprints(
            &desc,
            0,
            subresources,
            0,
            Some(footprints.as_mut_ptr()),
            Some(rows.as_mut_ptr()),
            None,
            Some(&mut total),
        )
    };
    // The last footprint's advertised extent can omit row-end padding.
    // The tiler reads a pitched slice, so the mapped buffer must include it.
    for (footprint, &rows) in footprints.iter().zip(&rows) {
        let format = footprint.Footprint;
        let pitched = u64::from(format.RowPitch)
            .checked_mul(u64::from(rows))?
            .checked_mul(u64::from(format.Depth))?;
        total = total.max(footprint.Offset.checked_add(pitched)?);
    }
    let kind = (desc.Width as u32, desc.Height, desc.Format.0);
    // The card may have no memory left for a fresh buffer. Missing one
    // landing makes the title's physics read the last landing's height and
    // the waves jump, so spend a reserve buffer first.
    let buffer = match host.read_back_buffer(total) {
        Some(buffer) => buffer,
        None => take_reserve(total).or_else(|| {
            static ONCE: std::sync::Once = std::sync::Once::new();
            ONCE.call_once(|| {
                tracing::warn!(total, ?kind, "no read-back buffer and the reserve is spent; a water kind the title's physics reads does not land this frame");
            });
            None
        })?
    };
    for (i, footprint) in footprints.iter().enumerate() {
        let to = D3D12_TEXTURE_COPY_LOCATION {
            // SAFETY: a borrowed pointer the location never releases.
            pResource: unsafe { std::mem::transmute_copy(&buffer) },
            Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: *footprint },
        };
        let from = D3D12_TEXTURE_COPY_LOCATION {
            // SAFETY: as above.
            pResource: unsafe { std::mem::transmute_copy(texture) },
            Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: i as u32 },
        };
        // SAFETY: an open list; the texture is in the copy-source state.
        unsafe { list.CopyTextureRegion(&to, 0, 0, 0, &from, None) };
    }
    // Recorded here and landed in `land` when the list has run; the two are
    // separated by a submission, so counting both sides is the only way to
    // see where a copy is lost.
    static RECORDED: AtomicU64 = AtomicU64::new(0);
    let n = RECORDED.fetch_add(1, Ordering::Relaxed) + 1;
    if n.is_power_of_two() {
        tracing::warn!(n, ?kind, "a texture read-back was recorded (VICTORY_TEXTURE_BACK)");
    }
    Some(Back { buffer, width: total, kind, footprints, rows, mips, layout: target.layout, ticket: target.ticket })
}

/// Where a landed ocean height map goes for analysis (`VICTORY_TEXBACK_DUMP`
/// names a directory): at most 32 files, every 8th landing of the 256x256
/// R32_FLOAT map, the tiled bytes as they land. A height field is smooth and
/// its values are small; one landed with the wrong pipe or bank XOR is
/// neither, which tells right from wrong without a console to compare the
/// bytes against.
fn dump_height(tiled: &[u8], sample: u64) {
    let Some(dir) = std::env::var_os("VICTORY_TEXBACK_DUMP") else { return };
    let dir = std::path::PathBuf::from(dir);
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(dir.join(format!("height-{}-{sample:03}.bin", std::process::id())), tiled);
}

/// The same for the inland 256x256 R8 surface, whose value is the question:
/// every landing of it here has been 100% zero (88 of 88 on 2026-12-03
/// 22:07) while the player's boat and the swim were both right, so the zero
/// is not what throws a hull -- but whether zero is what the card drew, or
/// what a copy of nothing looks like, is not answerable from the count. A
/// file per landing, with its address in the name, lets the bytes be looked
/// at: an R8 water depth holds a smooth field, and a copied-nothing holds
/// only one value.
fn dump_inland(tiled: &[u8], at: usize, sample: u64) {
    let Some(dir) = std::env::var_os("VICTORY_TEXBACK_DUMP") else { return };
    let dir = std::path::PathBuf::from(dir);
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(
        dir.join(format!("inland-{}-{sample:03}-{at:09x}.bin", std::process::id())),
        tiled,
    );
}

/// What a float read-back of a water kind holds, when it cannot be water:
/// `Some((lo, hi, bad))`.
///
/// The ocean's height map is R32_FLOAT in metres and its displacement map
/// R32G32_FLOAT in the same units; a whole session of good landings held
/// ±1.04 (2026-12-03, 183 landings). Anything past a kilometre came from
/// somewhere other than a wave: the textures the title writes that share this
/// kind's shape but are not water (their host copy never refreshed, so a
/// read-back returns the stale bytes) held 1e6 everywhere, which is this
/// fork's own frame-rate sentinel for "no limit" read as a float. Landing it
/// writes that across the height field, the physics reads a sea a million
/// metres high, and a boat beside it leaves the water at once.
///
/// A field of one value is NOT refused: calm water is a level sea, and its
/// height map is zero everywhere. Refusing that stopped a real height map
/// from landing (0x988ce0000, 2026-12-03) and the physics then read heights
/// from before, which is what makes the surface jump.
fn not_water(tiled: &[u8], kind: (u32, u32, i32)) -> Option<(f32, f32, usize)> {
    const R32_FLOAT: i32 = 41;
    const R32G32_FLOAT: i32 = 16;
    // The inland water's lookup tables and volume: formats this function's
    // float reading cannot judge, and the ones that were landing as whole
    // fields of zeros (4096x64 f57: 7 of 8 landings 100% zero on 2026-12-03
    // 20:09, 4096x64 f62: 86-92% zero). A lookup table of zeros is not a
    // table any water uses; writing it over the title's own is what made the
    // swim jump and the boat turn over on that build.
    if kind.2 != R32_FLOAT && kind.2 != R32G32_FLOAT {
        if tiled.is_empty() {
            return None;
        }
        // 61 -- the 256x256 R8 surface -- is let through as it is, empty or
        // not. On 2026-12-03 18:41, when the far NPC boats floated right,
        // that surface landed 15 times at five addresses, the two that land
        // 100% zero among them, and the title read `distinct=1 min=128
        // max=128` from the ones that hold water in the run where they were
        // thrown too. Nothing about its bytes tells the two runs apart, so
        // refusing them on content is refusing the wrong thing.
        //
        // The rivers' lookup tables (f57, f62) and the 64x64 wave detail
        // (f50): a table of exact zeros is not a table any water uses.
        if matches!(kind.2, 50 | 57 | 62) && tiled.iter().all(|&b| b == 0) {
            return Some((0.0, 0.0, 0));
        }
        return None;
    }
    let stride = if kind.2 == R32_FLOAT { 4 } else { 8 };
    let (mut lo, mut hi, mut bad) = (f32::INFINITY, f32::NEG_INFINITY, 0usize);
    // Both channels of a displacement map, so that "all zero" below means
    // every texel of both, not just the x one.
    let mut any_nonzero = false;
    for chunk in tiled.chunks_exact(stride) {
        for at in (0..stride).step_by(4) {
            let v = f32::from_le_bytes([chunk[at], chunk[at + 1], chunk[at + 2], chunk[at + 3]]);
            if !v.is_finite() {
                bad += 1;
                continue;
            }
            if v != 0.0 {
                any_nonzero = true;
            }
            lo = lo.min(v);
            hi = hi.max(v);
        }
    }
    if bad != 0 {
        return Some((lo, hi, bad));
    }
    // A kilometre up or down is a thousand times the deepest water the title
    // has; a wave does not reach it.
    if !lo.is_finite() || lo.abs() > 1e3 || hi.abs() > 1e3 {
        return Some((lo, hi, bad));
    }
    // A displacement field of zeros everywhere says the water does not move
    // at that patch: no current, no direction. That is not a state the sea is
    // in -- a flat calm still has no displacement, but the title's own water
    // then writes the same near-zero values its neighbours hold, not an exact
    // zero across every texel of both channels (40 of 319 landings on
    // 2026-12-03, at five addresses no ship was near). The height goes with
    // it, so the physics is told a metre of wave with no direction under it
    // and the two are pulled apart -- which is a hull thrown over. Keep the
    // bytes already there (from before the card wrote, or an earlier landing)
    // rather than a still patch the title never wrote.
    //
    // The height map is exempt: a calm sea is zero everywhere and legitimate
    // (that is what refusing it cost on 2026-12-03: a real map stopped
    // landing and the surface jumped).
    if kind.2 == R32G32_FLOAT && bad == 0 && !any_nonzero {
        return Some((lo, hi, bad));
    }
    None
}

/// The smallest and largest finite values of a landed R32_FLOAT map and how
/// many are not finite, for the line that says a readback landed.
fn spread(tiled: &[u8]) -> (f32, f32, usize) {
    let (mut lo, mut hi, mut bad) = (f32::INFINITY, f32::NEG_INFINITY, 0usize);
    for chunk in tiled.chunks_exact(4) {
        let v = f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
        if !v.is_finite() {
            bad += 1;
            continue;
        }
        lo = lo.min(v);
        hi = hi.max(v);
    }
    (lo, hi, bad)
}

/// Once the list has run, tile its texels back into the same title allocation.
pub(crate) fn land(back: &Back) {
    static COPIED: AtomicU64 = AtomicU64::new(0);
    static STALE: AtomicU64 = AtomicU64::new(0);
    let _mapping = crate::watch::title_memory_reading();
    let _ticket_guard = TICKETS.lock().unwrap_or_else(|e| e.into_inner());
    if !back.ticket.valid.load(Ordering::Acquire) {
        let skipped = STALE.fetch_add(1, Ordering::Relaxed) + 1;
        if skipped.is_power_of_two() {
            tracing::warn!(skipped, "skipping texture readbacks whose title allocation changed");
        }
        // The copy into the buffer still ran with the list, so the buffer is
        // as reusable as any other.
        give_reserve(&back.buffer, back.width);
        return;
    }
    let (at, end) = back.range();
    let size = end - at;
    let mut tiled = vec![0u8; size];
    // Keep title bytes the subresources do not cover.
    if !crate::host::read_into(at as *const u8, &mut tiled) {
        static NO_READ: AtomicU64 = AtomicU64::new(0);
        let missed = NO_READ.fetch_add(1, Ordering::Relaxed) + 1;
        if missed == 1 || missed.is_power_of_two() {
            tracing::warn!(missed, at = format_args!("{at:#x}"), ?back.kind, "a texture copied back could not read its title allocation");
        }
        give_reserve(&back.buffer, back.width);
        return;
    }
    let mut data = std::ptr::null_mut();
    // SAFETY: our read-back buffer, written by the list that has run.
    unsafe {
        if back.buffer.Map(0, None, Some(&mut data)).is_err() || data.is_null() {
            return;
        }
    }
    for (i, (footprint, &rows)) in back.footprints.iter().zip(&back.rows).enumerate() {
        let (mip, slice) = (i as u32 % back.mips, i as u32 / back.mips);
        let f = footprint.Footprint;
        let pitch = f.RowPitch as usize;
        let len = pitch * rows as usize * f.Depth as usize;
        // SAFETY: the subresource's part of the mapped buffer.
        let linear = unsafe { std::slice::from_raw_parts(data.cast::<u8>().add(footprint.Offset as usize), len) };
        if let Err(e) = back.layout.tile(&mut tiled, mip, slice, linear, pitch, pitch * rows as usize) {
            static FAILED: AtomicU64 = AtomicU64::new(0);
            let failed = FAILED.fetch_add(1, Ordering::Relaxed) + 1;
            // Name the texture, so a kind whose tiling the fork cannot do is
            // identifiable without reproducing (the ocean's height and
            // displacement maps are what boats float on).
            static ONCE: std::sync::Once = std::sync::Once::new();
            ONCE.call_once(|| {
                tracing::warn!(?e, mip, slice, ?back.kind, "a texture copied back could not be tiled (logging its kind once, then every 128th)");
            });
            if failed.is_multiple_of(128) {
                tracing::warn!(?e, mip, slice, ?back.kind, failed, "a texture copied back could not be tiled");
            }
            // SAFETY: mapped above.
            unsafe { back.buffer.Unmap(0, None) };
            give_reserve(&back.buffer, back.width);
            return;
        }
    }
    // SAFETY: mapped above.
    unsafe { back.buffer.Unmap(0, None) };
    // Keep the old bytes when the copy cannot be water (see `not_water`):
    // writing 1e6 or one value across the field is what launched a boat.
    if let Some((lo, hi, bad)) = not_water(&tiled, back.kind) {
        static REFUSED: AtomicU64 = AtomicU64::new(0);
        let n = REFUSED.fetch_add(1, Ordering::Relaxed) + 1;
        if n == 1 || n.is_power_of_two() {
            tracing::warn!(n, at = format_args!("{at:#x}"), lo, hi, bad, ?back.kind, "a water readback held no water: left the title's bytes as they were");
        }
        give_reserve(&back.buffer, back.width);
        return;
    }
    crate::host::copy_mapped(at as *mut u8, tiled.as_ptr(), size, true);
    give_reserve(&back.buffer, back.width);
    let copied = COPIED.fetch_add(1, Ordering::Relaxed) + 1;
    if back.kind == (256, 256, 41) {
        // WARN, not info: the launcher's log keeps warn and up, and whether
        // the ocean's height map lands (and what it holds) is what a wave
        // bug turns on. Counted apart from the other water kinds so their
        // landings do not hide this one's.
        static OCEAN: AtomicU64 = AtomicU64::new(0);
        let n = OCEAN.fetch_add(1, Ordering::Relaxed) + 1;
        if n == 1 || n.is_multiple_of(64) {
            let (lo, hi, bad) = spread(&tiled);
            tracing::warn!(n, copied, bytes = size, at = format_args!("{at:#x}"), lo, hi, bad, "the ocean height map landed in title memory");
        }
        if n.is_multiple_of(8) && n / 8 <= 32 {
            dump_height(&tiled, n / 8);
        }
    } else if back.kind == (256, 256, 16) {
        // The ocean's displacement map: what a boat's attitude comes from as
        // much as the height (the title's physics samples both). Its values
        // were never looked at, so a wrong field here would sit behind every
        // sinking and every launch, unsaid.
        static DISP: AtomicU64 = AtomicU64::new(0);
        let n = DISP.fetch_add(1, Ordering::Relaxed) + 1;
        if n == 1 || n.is_multiple_of(16) {
            let (lo, hi, bad) = spread(&tiled);
            tracing::warn!(n, copied, bytes = size, at = format_args!("{at:#x}"), lo, hi, bad, "the ocean displacement map landed in title memory");
        }
    } else if matches!(back.kind, (256, 256, 61) | (64, 64, 50) | (2048, 128, 62) | (4096, 64, 62) | (4096, 64, 57)) {
        // The inland water. Counted apart from the others, and reported at a
        // fixed interval, because the sampling below hid this entirely: the
        // 256x256 R8 surface is what the far NPC boats float on, and whether
        // it lands at all was unanswerable from a log that printed only when
        // `copied` happened to be 1 or a multiple of 512.
        static INLAND: AtomicU64 = AtomicU64::new(0);
        let n = INLAND.fetch_add(1, Ordering::Relaxed) + 1;
        if back.kind == (256, 256, 61) && n / 8 <= 64 && n.is_multiple_of(8) {
            dump_inland(&tiled, at, n / 8);
        }
        if n == 1 || n.is_multiple_of(64) {
            // The count is over the whole map either way, which on a 16 KiB
            // surface is nothing next to the tiling above; the histogram this
            // used to build was thrown away.
            let zeros = tiled.iter().filter(|&&b| b == 0).count();
            tracing::warn!(
                n,
                copied,
                bytes = size,
                at = format_args!("{at:#x}"),
                ?back.kind,
                zeros,
                "inland water landed in title memory"
            );
        }
    } else if copied == 1 || copied.is_multiple_of(512) {
        tracing::warn!(copied, bytes = size, at = format_args!("{at:#x}"), ?back.kind, "texture readback landed");
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_readbacks_for_changed_allocations_are_invalidated() {
        let first = track(91, 0x1000, 0x2000);
        let next = track(92, 0x2000, 0x3000);
        let far = track(93, 0x4000, 0x5000);

        remapped(0x0f00, 0x200);
        assert!(!first.valid.load(Ordering::Acquire));
        assert!(next.valid.load(Ordering::Acquire));
        replaced(0x2000);
        assert!(!next.valid.load(Ordering::Acquire));
        assert!(far.valid.load(Ordering::Acquire));

        released(93);
        assert!(!far.valid.load(Ordering::Acquire));
        assert!(track(94, 0x2000, 0x3000).valid.load(Ordering::Acquire));
    }
}
