# Starts the title on an NVIDIA laptop/desktop GPU using the cool_fox engine baseline
# (Series S 2-plane Compose UI, Wave32 fixes, synchronous bake uploads, residency guard),
# plus optional render-scale/upscaler hooks and automatic 4-6 GB VRAM / 16 GB RAM tuning.
#   scripts\play-nvidia.ps1 -Exe <path of your own copy's executable>
# -Output          output (display/swap-chain) size, e.g. '1920x1080' (default: the low-VRAM table's 1080p)
# -RenderScale     internal render scale (default '' = the table's 0.6667, i.e. 1280x720 in a 1080p output;
#                  on the DLSS/FidelityFX path the scale is mapped onto the nearest DLSS mode instead)
# -UseFsr          use AMD FSR4 instead of the title's own temporal upscaler on Series S (heavier & falls back to NewBE on NVIDIA)
# -OwnUpscaler     use title's own temporal upscaler instead of FSR (enabled automatically on Series S NVIDIA unless -UseFsr)
# -SmoothMotion    run victory_sm.exe copy instead of victory.exe (RTX 40/50 only)
# -SeriesX         use Series X profile instead of Series S (heavier on 4 GB VRAM)
# -Safe            without thin lists / join parts / upload ahead (troubleshooting)
# -RayTracing      enable the title's ray-traced indirect light (heavier on 4 GB VRAM)
# -Log             write logs to a file instead of only the console
# -LogLevel        tracing level (default 'warn' for max FPS; use 'info' when capturing diag logs)
# -Build           release (default if built, fastest) or diag (full diagnostics)
# -More            extra overrides: -More @{VICTORY_RENDER_SCALE='0.5'}
param(
    [Parameter(Mandatory)][string]$Exe,
    [string]$Output = '',
    [string]$RenderScale = '',
    [switch]$OwnUpscaler,
    [switch]$UseFsr,
    [switch]$SmoothMotion,
    [switch]$SeriesX,
    [switch]$Safe,
    [switch]$RayTracing,
    [string]$Log = '',
    [string]$LogLevel = 'warn',
    [ValidateSet('auto', 'diag', 'release')][string]$Build = 'auto',
    [hashtable]$More = @{}
)

# Detect discrete NVIDIA VRAM (MiB) and host RAM (GiB) to tune laptop headroom automatically.
$vramMb = 0
try {
    $smi = & nvidia-smi --query-gpu=memory.total --format=csv,noheader,nounits 2>$null
    if ($smi) {
        $vramMb = ($smi | ForEach-Object { ($_ -as [int]) } | Measure-Object -Maximum).Maximum
    }
} catch {}
if ($vramMb -le 0) {
    try {
        $vramMb = [int]((Get-CimInstance Win32_VideoController | Where-Object { $_.Name -match 'NVIDIA' } | Select-Object -First 1).AdapterRAM / 1MB)
    } catch {}
}
$ramGb = 0
try {
    $ramGb = [int][Math]::Round((Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory / 1GB)
} catch {}

$lowVram = ($vramMb -gt 0 -and $vramMb -le 6144)
$lowRam = ($ramGb -gt 0 -and $ramGb -le 20)

$settings = @{
    # Fast cool_fox pareto-residency engine set (Series S / NVIDIA verified baseline).
    VICTORY_AMBIENT = '1.2'; VICTORY_AMBIENT_FLOOR = '1.2'; VICTORY_SHADOW_LIFT = '1.2'
    VICTORY_AMBIENT_AIR = '1.5'; VICTORY_AMBIENT_MOST = '2'
    VICTORY_TEXTURE_NO_WAIT = '1'; VICTORY_RELAY = '2'; VICTORY_WIDE_BACK = '1'; VICTORY_CARD_REHASH_RUNS = '1'
    # §22's STORE_BESIDE / GUARD_HOT are REMOVED (2026-12-02 09:41). They
    # were added on foxhound's word that they change no picture, but the
    # play right after them reported characters still going black, and the
    # state the user calls "almost perfect, no flashing" (§17/§18) did not
    # have them. Back to that state.
    # §25's PLANE_SAME and BURY_ASIDE stay '0' as a guard only: the
    # installed binary (2ff53626) has neither. See doc §25.8 / §25.9.
    VICTORY_PLANE_SAME = '0'
    VICTORY_BURY_ASIDE = '0'
    VICTORY_TEXTURES_IN_PC = '0'
    # Back on the §17 baseline binary ("picture almost perfect, no flashing").
    # §19's ASYNC_SUBMIT / SUBMIT_PRIORITY and §20's WIDE_MERGE are gone:
    # the eight-thread copy-back coincided with a fully black picture. The
    # ordered submit thread is still on -- THIN=1 (below) starts it
    # implicitly, and info logs measured it at 47 ms a frame.
    # Proven batch work that stays: INDIRECT_WINDOW / INDIRECT_BATCH collapse
    # the per-record clamp dispatches, INDIRECT_CARD_BUDGET keeps their
    # atomics off the bus. KEEP_SNAPSHOTS stays OFF by default (see the
    # optional switch near the end of this file).
    VICTORY_JOIN_COPIES = '1'; VICTORY_INDIRECT_WINDOW = '1'; VICTORY_RELAY_COPY = '1'; VICTORY_CARD_STEPS = '2'
    VICTORY_INDIRECT_BATCH = '2'; VICTORY_MAP_THREADS = '1'; VICTORY_TITLE_PRIORITIES = '0'
    VICTORY_CARD_AWAKE = '1'; VICTORY_SHOW_AFTER = '1'
    # Keep safe speed ports on, but keep Port 2/5 (DESCRIPTORS/CBV) off to avoid black-face fallback misses.
    VICTORY_PORT_CONSTANTS = '1'; VICTORY_PORT_DESCRIPTORS = '0'
    VICTORY_PORT_CBV = '0'; VICTORY_PORT_GUARD = '1'; VICTORY_PORT_JOURNAL = '1'
    VICTORY_LEVELS_ON_DEMAND = '1'; VICTORY_CARD_BUFFERS_MIN_MB = '1'
    # §17 baseline behaviour: NaN AND +/-Inf are zeroed at the shader export.
    # That is what removed the white material flashes; it also makes the sun
    # black, the one known cosmetic cost of this baseline. Keep it -- fixing
    # it in §20 produced a fully black picture.
    VICTORY_NAN_SCRUB = '1'
    # Composer fallback for non-finite pixels that escaped the scrub:
    # 'dark' clamps them to black (the §17 baseline with no flashing),
    # 'white' restores the old 1.0 behaviour, '0' is plain saturate.
    VICTORY_COMPOSE_NAN = 'dark'
    # Ported from foxhound: clear the unused fields of placed views so equal
    # views share one host view. Without it the 4,194,304-shape table filled
    # in ~20 min of water scenes, leaked 3.3 GB and doubled frame time.
    # Set to '0' to restore the old behaviour if any material looks wrong.
    VICTORY_PLACED_NORMAL = '1'
    # Brief wait once per new pipeline without multi-second frame stalls.
    # 500 is right: 3000 was measured (10:41) and did not remove the black --
    # it cut the draws dropped for want of a pipeline from 712 to ~270 a frame,
    # but the black seconds were the title's own loading screen (2 draws/frame
    # at 13 fps), so the longer wait only added stalls. Back to 500.
    VICTORY_PIPELINE_WAIT_MS = '500'
    # NVIDIA caps the shader-visible view heap at 1,000,000. The title's own
    # heap is 1,245,184 slots, so every slot given to our dynamic descriptor
    # tables is one of the title's views reading the null slot. On NVIDIA the
    # old code ignored VICTORY_DYNAMIC_SLOTS and always took 262,144; 131,072
    # leaves 196,608 more of the title's views mapped (fewer wrong-colour
    # flashes on sky / ground / water). Unset restores 262,144.
    VICTORY_DYNAMIC_SLOTS = '524288'
    VICTORY_DYNAMIC_SLOTS_CAPPED = '131072'
    # §26's RIPE_BLOCKS=2 and ASK_FIRST=1 are REMOVED (2026-12-02 09:41):
    # the play with them reported unstable character materials and a worse
    # picture. RIPE_BLOCKS below its default makes blocks be made and used at
    # once, which pool.rs's own note ties to page faults on lists already on
    # the card. Both back to their defaults, as in the "almost perfect"
    # state. JOIN_PARTS=8 / THIN=1 / UPLOAD_AHEAD=1 are set in the -not
    # $Safe block below and were always on.
    # Disable D3D background shader recompile threads competing with 6P+4E laptop cores.
    VICTORY_D3D12_BACKGROUND = '0'
    VICTORY_LOG = $LogLevel
    # DEPTH CHANGE (20:55): turn the fork's measured defaults ON.
    # apps\victory\src\defaults.rs holds ~70 switches (RELAY / CARD_STEPS /
    # INDIRECT_*, SUBMIT_FRAMES, SHOW_AFTER, TEXTURE_NO_WAIT, RT pipeline
    # skips, the LOW_VRAM 4-6 GB table, game settings.xml fixes), all measured
    # on a 4-6 GB card. DEFAULTS=0 switched EVERY one of them off while this
    # script named only ~24, so the layer ran with most of its speed work
    # disabled -- the main reason frames fell into single digits. defaults.rs
    # only fills UNSET variables, so anything set above or below WINS.
    VICTORY_DEFAULTS = '1'
    # Overrides for THIS machine: defaults.rs assumes DLSS + frame generation
    # on the measured PC, but we have neither Streamline nor an RTX 40.
    VICTORY_DLSS = '0'; VICTORY_DLSS_MODE = 'quality'; VICTORY_STREAMLINE_PRESENT = '0'
    VICTORY_OWN_UPSCALER = '1'; VICTORY_FSR_FRAMEGEN = '0'; VICTORY_FRAMEGEN_X = '0'
    # FRAME RATE: this is the coupled switch. victory-gpu's frame clock ticks
    # at this interval, and apps\victory\src\frame_rate.rs patches the title's
    # own 30 fps (three byte-verified reads) to the matching rate. 0 means
    # "no limit" for both, so the title's flat 33.3 ms pacing is gone.
    # 16 = 60 fps, 8.333 = 120, if you want a cap.
    VICTORY_FRAME_INTERVAL_MS = '0'
    VICTORY_HELPER_PRIORITY = '0'
    # The pipeline book must stay on: `warm --used` needs it, and without it
    # every first run recompiles pipelines while playing.
    VICTORY_PIPELINE_BOOK = '1'
    # Mouse look + keyboard key prompts (ported from the 2026.11.30.03 tree).
    # bindings.ini maps keys/mouse buttons to pad controls; the captured mouse
    # becomes the stand-in pad's right stick so the camera turns with the mouse.
    VICTORY_MNK = '1'
    VICTORY_MOUSE_CAPTURE = '1'
    VICTORY_MNK_BINDINGS = (Join-Path $PSScriptRoot 'bindings.ini')
    # Chinese key-cap labels (左键/右键/鼠标) need the IME out of the way on focus.
    VICTORY_IME_ENGLISH = '1'
    # Textures the title paints through another view (its characters' skin and
    # decorations are baked into such textures at load, draw.rs `early_budgets`)
    # are looked at again every N frames -- and between two looks the card goes
    # on showing the state of the look before, "seen as textures flickering
    # between two states" (draw.rs `painted_every`). N IS FRAMES, NOT SECONDS:
    # 30 was chosen when the layer ran at 20-30 fps, i.e. about one second; at
    # this machine's 4-6 fps 30 frames is FIVE TO SEVEN SECONDS of a character
    # showing its previous skin, which is the "character materials are
    # unstable" report. 10 frames is 1.5-2.5 s here (0.3-0.5 s at 30 fps), and
    # a look reads only 48 KiB, so ten times as many looks is cheap. 90
    # (20:18-20:26) left sky/ground/water wrong for longer; 0 turns the
    # mechanism off and such a texture is never looked at again until its slot
    # is written. Set '4' for 0.7-1 s here if the character still flickers.
    VICTORY_PAINTED_EVERY = '10'
    # Read that pace in TIME rather than in frames. Only the s31 binary reads
    # this (victory.exe.s31-timepace.bin, 36821722); the installed baseline
    # 2ff53626 has no such code and ignores it. Why it exists: ten frames is a
    # third of a second at 30 fps, but 2 s at 5 fps and 3-10 s at 1-3 fps --
    # and those are the reported thresholds (characters' skin below about
    # 5 fps, the sky below about 3). With it on, a frame that takes 200 ms gets
    # 2 frames instead of 10, so the staleness stays a third of a second.
    VICTORY_PAINTED_TIME = '1'
    # Share of the card's budget host texture copies may fill. 86 was the
    # better-performing setting in the 18:58-20:10 session; 93 (20:18-20:26)
    # felt worse. Keep both occurrences in sync: the lowVram block below sets
    # this again.
    VICTORY_TEXTURE_ROOM_PERCENT = '86'
}

if (-not $SeriesX -and -not $UseFsr) {
    # Series S enables AMD FSR4 ACO by default, which fails ACO deserialization on PC (NewBE
    # fallback) and stalls/TDRs 4 GB laptop GPUs; use the title's lightweight temporal upscaler.
    $settings.VICTORY_OWN_UPSCALER = '1'
}
if ($OwnUpscaler) {
    $settings.VICTORY_OWN_UPSCALER = '1'
}

if ($Safe) {
    $settings.VICTORY_UNDER_WIDE = '0'; $settings.VICTORY_LAND_ECHO = '0'
} else {
    $settings.VICTORY_THIN = '1'
    $settings.VICTORY_JOIN_PARTS = '8'
    $settings.VICTORY_UPLOAD_AHEAD = '1'
}

if ($RayTracing) {
    $settings.VICTORY_BVH_BUILDER = '1'
} else {
    $settings.VICTORY_BVH_MISS = '1'
    # 2026-12-02: skipping the RT-preparation passes measured +32% on this
    # 4 GB machine (4.2 -> 7.0 fps), so it is on by default now. Set
    # VICTORY_RT_WORK_OFF=0 explicitly to A/B the old behaviour.
    $rtOffPaths = @('rt_off_hashes.txt') + $(if ($env:VICTORY_RT_WORK_OFF -ne '0') { 'rt_work_off_hashes.txt' }) | ForEach-Object { Join-Path $PSScriptRoot $_ } | Where-Object { Test-Path $_ }
    if ($rtOffPaths) {
        $rtOffHashes = Get-Content $rtOffPaths | ForEach-Object { $_ -split '[,\s]+' } | ForEach-Object { $_.Trim() } | Where-Object { $_ -and -not $_.StartsWith('#') }
        if ($rtOffHashes.Count -gt 0) {
            # 2026-12-02: VIctory-LITE carries 5 extra non-RT GPU passes on top
            # of the 43 Dathinel/cool_fox hashes (decal defrag, heat haze,
            # RT-only light probes). Measured 7.6 fps with these 5, 7.9 with
            # the full LITE set. Pure config: no rebuild, cache key unchanged.
            # Override with VICTORY_EXP_SKIP_EXTRA, or disable with
            # VICTORY_SKIP_EXTRA_OFF=1 to A/B the old behaviour.
            $extraHashes = @('02384a60fda6f2d0', '731a39171b568298',
                             '3592426e3e9142d8', '4a1a6cda9de2974b',
                             '14264103296aa43a')
            if ($env:VICTORY_EXP_SKIP_EXTRA) {
                $extraHashes = $env:VICTORY_EXP_SKIP_EXTRA -split '[,\s]+' | ForEach-Object { $_.Trim() } | Where-Object { $_ }
            } elseif ($env:VICTORY_SKIP_EXTRA_OFF -eq '1') {
                $extraHashes = @()
            }
            $settings.VICTORY_SKIP_PIPELINES = (($rtOffHashes + $extraHashes) -join ',')
        }
    }
}

if ($lowRam -and -not $lowVram) {
    $settings.VICTORY_WINDOWS_BAR_MB = '3072'
}

if ($lowVram) {
    # 4-6 GB VRAM laptops (e.g. RTX 3050 4 GB): 1080p output, keep BAR
    # windows off (0) so local VRAM isn't spilled to shared RAM, keep 384 MB
    # card buffers, and stage up to 256 MB / 500 ms per frame. Render scale
    # stays 0.5: 0.4 (20:18-20:26) only made the picture softer without
    # helping frames -- the layer's submitting thread, not pixel fill, is
    # the bottleneck (foxhound README).
    #
    # 512 = the exact state the user called "画面表现几乎完美，没有闪烁"
    # (documented §19.1, feedback on the §17+§18 build). Do not lower this to
    # "buy frames": §21's 384 was measured at +1-2 fps and is what made
    # characters go black sometimes (`min_mip_for_dim` drops a texture whose
    # side EXCEEDS the cap to a lower mip, and a placed view that still names
    # the missing top mip samples nothing -> black). §22 reverted it for the
    # same reason. A 4 GB card's black faces are a known low-VRAM problem in
    # this family of layers (foxhound issues #5/#15/#19); the fix is not a
    # smaller cap.
    # 0.6667 = 1280x720 inside the 1080p output, the target the project is
    # built around ("720p internal"). The old 0.5 (960x540) was the visibly
    # blurry picture this table used to produce; it is only kept as the
    # -RenderScale 0.5 escape hatch.
    $settings.VICTORY_DISPLAY_MODE = '1920x1080'
    $settings.VICTORY_OWN_UPSCALER = '1'
    $settings.VICTORY_RENDER_SCALE = '0.6667'
    $settings.VICTORY_LEVELS_ON_DEMAND = '0'
    $settings.VICTORY_TEXTURE_MAX_DIM = '512'
    $settings.VICTORY_CARD_BUFFERS_MB = '384'
    $settings.VICTORY_WINDOWS_BAR_MB = '0'
    $settings.VICTORY_TEXTURE_ROOM_PERCENT = '86'   # must match the base table above
    # 2026-12-02 22:05: compromise between the two measured pairs.
    #   96 MB /  32 ms -> 7.3 fps, extra 210 ms frame at world entry (starved)
    #  256 MB / 500 ms -> 7.5-7.7 fps, but every frame may spend up to 500 ms
    # 250 ms is draw.rs's own fallback when the variable is missing, so it is
    # the natural midpoint; 192 MB is the midpoint of the two byte budgets.
    $settings.VICTORY_TEXTURE_STAGE_MB = '192'
    $settings.VICTORY_TEXTURE_STAGE_MS = '250'
    $settings.VICTORY_EARLY_TEXTURES_MS = '20'
    $settings.VICTORY_BAKE_TEXTURES_MS = '2500'
}

# ---------------------------------------------------------------- output ---
# VICTORY_DISPLAY_MODE is the television the console tells the title it is on.
# It is what the title builds its swap chain and HUD for, so it is the output
# size; the internal scene size is the render scale (or DLSS mode) applied to
# it. Keep them separate: lowering DISPLAY_MODE does NOT shrink the title's
# 1080p output target, it only changes what the title believes its display is.
if ($Output) {
    if ($Output -notmatch '^\s*(\d{3,4})\s*[xX]\s*(\d{3,4})\s*$') {
        Write-Host "Output must look like 1920x1080 (got '$Output')." -ForegroundColor Red
        return
    }
    $settings.VICTORY_DISPLAY_MODE = ('{0}x{1}' -f [int]$Matches[1], [int]$Matches[2])
}

# The two upscaler paths read the scale from the same title constant, so a
# VICTORY_RENDER_SCALE patch and prepare_upscaler cannot coexist. With either
# path asked for, -RenderScale is mapped onto the nearest DLSS/FidelityFX
# mode instead of being written as a scale.
$wantsDlss = ($settings.VICTORY_DLSS -eq '1') -or ($env:VICTORY_EXP_DLSS -eq '1')
$wantsFfx  = ($settings.VICTORY_FSR_PATH -eq '1') -or ($env:VICTORY_EXP_FSR_PATH -eq '1')
$upPath    = $wantsDlss -or $wantsFfx

# Render scale is applied AFTER the low-VRAM table above. It used to be set
# before it, so every -RenderScale was silently put back to 0.5 on this
# laptop and the launcher could not change the internal resolution at all.
if ($RenderScale) {
    $askedScale = 0.0
    if (-not [double]::TryParse($RenderScale, [ref]$askedScale) -or $askedScale -lt 0.2 -or $askedScale -gt 1.0) {
        Write-Host "RenderScale must be a number from 0.2 to 1.0 (got '$RenderScale')." -ForegroundColor Red
        return
    }
    if ($upPath) {
        # Nearest DLSS ratio: 1.0 / 0.667 / 0.58 / 0.5 / 0.333.
        $mode = if ($askedScale -ge 0.9) { 'dlaa' }
                elseif ($askedScale -ge 0.62) { 'quality' }
                elseif ($askedScale -ge 0.54) { 'balanced' }
                elseif ($askedScale -ge 0.42) { 'performance' }
                else { 'ultraperformance' }
        $settings.VICTORY_DLSS_MODE = $mode
        $settings.Remove('VICTORY_RENDER_SCALE')
        Write-Host "RenderScale $askedScale -> DLSS mode '$mode' (the upscaler path owns the scene size)." -ForegroundColor DarkGray
    } else {
        # The title's own temporal pass asserts at 0.75 and above on this
        # build (measured: 0.75 and 1.0 both exit seconds after the window).
        if ($askedScale -ge 0.75) {
            Write-Host "RenderScale $askedScale is rejected on the title's own upscaler (it asserts at 0.75+)." -ForegroundColor Yellow
            Write-Host "Using 0.6667 instead (1280x720 inside a 1920x1080 output). Use VICTORY_EXP_FSR_PATH=1 or VICTORY_EXP_DLSS=1 for a bigger scene." -ForegroundColor Yellow
            $askedScale = 0.6667
        }
        $settings.VICTORY_RENDER_SCALE = $askedScale.ToString('0.####', [Globalization.CultureInfo]::InvariantCulture)
        $settings.VICTORY_OWN_UPSCALER = '1'
    }
    # Keep the reporting mode and the host swap chain on the resolution this
    # build was measured at unless -Output asked for another one.
    if (-not $Output) { $settings.VICTORY_DISPLAY_MODE = '1920x1080' }
}

foreach ($k in $More.Keys) { $settings[$k] = $More[$k] }

# Last line of defence for a hand-edited table or VICTORY_EXP_RENDER_SCALE.
# Only the own-upscaler path is limited: the FidelityFX/DLSS path accepts up
# to 1.0 (it crashes only if DLSS does not take the upscale, which the run
# reports by itself).
$finalScale = 0.0
if (-not $upPath -and [double]::TryParse([string]$settings.VICTORY_RENDER_SCALE, [ref]$finalScale) -and $finalScale -ge 0.75) {
    Write-Host "VICTORY_RENDER_SCALE=$finalScale would assert on the title's own upscaler; falling back to 0.6667." -ForegroundColor Yellow
    $settings.VICTORY_RENDER_SCALE = '0.6667'
    $settings.VICTORY_OWN_UPSCALER = '1'
}

# ---- Darner v2026.12.01.02 card-memory experiments (2026-12-02) ----
# Runtime settings only: the exe is untouched, so the 2.6 GB shader cache
# stays valid. Every line is off unless its VICTORY_EXP_* variable is set,
# which makes an A/B a matter of one environment variable: no edit, no
# rebuild. Darner keeps 4096 MiB for by-address arenas and leaves the texture
# queue room for copies of title buffers; this 4 GB fork defaults to
# budget/8 (512 MiB) and 384 MiB of card buffers, so shader-addressed title
# memory falls back to PC memory and crosses the bus every frame.

# ---- Verified best on this machine (2026-12-02, 13 A/B runs) ----
# Baseline 4.2 fps -> 7.2 fps, 1% low 1.5 -> 4.0, longest frame 848 -> 251 ms.
# These three are now DEFAULTS for PLAY_AUTHOR.cmd: no environment variable,
# no rebuild, and the 2.6 GB shader cache stays valid. Every VICTORY_EXP_*
# line below still overrides its value, so an A/B needs no edit.
# Rejected (measured worse): PORT_CONSTANTS=0 (4.3), CARD_MB=4096 (5.1),
# BUFFERS/ROOM_FOR_BUFFERS combo (5.4), HEAP_SYNC=0 (6.5, dark),
# SUBMIT_FRAMES=1 + LATE_WAIT_WRITES=0 (4.3, dark), loader engine hot
# patches (7.0 but longer frames; not present in this exe).
$settings.VICTORY_MEMORY_CARD_MB           = '2048'
$settings.VICTORY_TEXTURE_BUDGET_MB        = '1536'
$settings.VICTORY_CARD_ROOM_FOR_TARGETS_MB = '1024'
# 2026-12-02: VIctory-LITE 4 GB deltas. Together with the 5 extra skip hashes
# above these measured 7.9 fps (vs 7.0 with F alone), 0 dark frames. Plain
# runtime switches -- no rebuild, shader-cache key unchanged. Note the
# lowVram block earlier set 86 / 384; these lines intentionally override it.
$settings.VICTORY_TEXTURE_ROOM_PERCENT     = '94'
$settings.VICTORY_CARD_BUFFERS_MB          = '512'
$settings.VICTORY_CARD_BUFFERS_MIN_KB      = '64'

if ($env:VICTORY_EXP_CARD_MB)          { $settings.VICTORY_MEMORY_CARD_MB         = $env:VICTORY_EXP_CARD_MB }
if ($env:VICTORY_EXP_BUFFERS_MB)       { $settings.VICTORY_CARD_BUFFERS_MB        = $env:VICTORY_EXP_BUFFERS_MB }
if ($env:VICTORY_EXP_BUFFERS_MIN_KB)   { $settings.VICTORY_CARD_BUFFERS_MIN_KB    = $env:VICTORY_EXP_BUFFERS_MIN_KB }
if ($env:VICTORY_EXP_ROOM_PERCENT)     { $settings.VICTORY_TEXTURE_ROOM_PERCENT   = $env:VICTORY_EXP_ROOM_PERCENT }
if ($env:VICTORY_EXP_ROOM_FOR_BUFFERS) { $settings.VICTORY_CARD_ROOM_FOR_BUFFERS  = $env:VICTORY_EXP_ROOM_FOR_BUFFERS }
if ($env:VICTORY_EXP_HEAP_RECHECK)     { $settings.VICTORY_HEAP_RECHECK           = $env:VICTORY_EXP_HEAP_RECHECK }
if ($env:VICTORY_EXP_PORT_CONSTANTS)   { $settings.VICTORY_PORT_CONSTANTS         = $env:VICTORY_EXP_PORT_CONSTANTS }
if ($env:VICTORY_EXP_RENDER_SCALE)     { $settings.VICTORY_RENDER_SCALE           = $env:VICTORY_EXP_RENDER_SCALE }
if ($env:VICTORY_EXP_TEXTURE_MAX_DIM)  { $settings.VICTORY_TEXTURE_MAX_DIM        = $env:VICTORY_EXP_TEXTURE_MAX_DIM }
if ($env:VICTORY_EXP_TEXTURE_BUDGET_MB) { $settings.VICTORY_TEXTURE_BUDGET_MB      = $env:VICTORY_EXP_TEXTURE_BUDGET_MB }
if ($env:VICTORY_EXP_TARGETS_MB)        { $settings.VICTORY_CARD_ROOM_FOR_TARGETS_MB = $env:VICTORY_EXP_TARGETS_MB }
if ($env:VICTORY_EXP_PIPELINE_WAIT_MS) { $settings.VICTORY_PIPELINE_WAIT_MS        = $env:VICTORY_EXP_PIPELINE_WAIT_MS }
if ($env:VICTORY_EXP_WIDE_BACK)        { $settings.VICTORY_WIDE_BACK               = $env:VICTORY_EXP_WIDE_BACK }
if ($env:VICTORY_EXP_LOW_SHADOWS)       { $settings.VICTORY_LOW_SHADOWS            = $env:VICTORY_EXP_LOW_SHADOWS }
if ($env:VICTORY_EXP_LOW_VOLUMETRIC)    { $settings.VICTORY_LOW_VOLUMETRIC         = $env:VICTORY_EXP_LOW_VOLUMETRIC }
if ($env:VICTORY_EXP_LOD_SCALE)         { $settings.VICTORY_LOD_SCALE              = $env:VICTORY_EXP_LOD_SCALE }
if ($env:VICTORY_EXP_SMALL_CULL)        { $settings.VICTORY_SMALL_CULL             = $env:VICTORY_EXP_SMALL_CULL }
if ($env:VICTORY_EXP_HEAP_SYNC)         { $settings.VICTORY_HEAP_SYNC              = $env:VICTORY_EXP_HEAP_SYNC }
if ($env:VICTORY_EXP_SUBMIT_FRAMES)      { $settings.VICTORY_SUBMIT_FRAMES          = $env:VICTORY_EXP_SUBMIT_FRAMES }
if ($env:VICTORY_EXP_LATE_WAIT_WRITES)  { $settings.VICTORY_LATE_WAIT_WRITES       = $env:VICTORY_EXP_LATE_WAIT_WRITES }
# Dathinel's 4 GB notes name CARD_STEPS=2 as a card-load source. A/B only;
# stage 2 also guarantees the ordering of title buffer copies, so leave the
# default (2) alone unless a measured run proves otherwise.
if ($env:VICTORY_EXP_CARD_STEPS)       { $settings.VICTORY_CARD_STEPS             = $env:VICTORY_EXP_CARD_STEPS }

# 2026-12-02: VIctory-LITE (vix0e0e, 4 GB / 16 GB build) configuration deltas.
# All are plain VICTORY_* runtime switches present in this fork's source, so
# they need no rebuild and leave the shader-cache key untouched.
if ($env:VICTORY_EXP_JOIN_PARTS)      { $settings.VICTORY_JOIN_PARTS            = $env:VICTORY_EXP_JOIN_PARTS }
if ($env:VICTORY_EXP_CARD_AWAKE)      { $settings.VICTORY_CARD_AWAKE            = $env:VICTORY_EXP_CARD_AWAKE }
if ($env:VICTORY_EXP_TEXTURE_NO_WAIT) { $settings.VICTORY_TEXTURE_NO_WAIT       = $env:VICTORY_EXP_TEXTURE_NO_WAIT }
if ($env:VICTORY_EXP_WINDOW_KB)       { $settings.VICTORY_WINDOW_KB             = $env:VICTORY_EXP_WINDOW_KB }
if ($env:VICTORY_EXP_WINDOW_TAILS)    { $settings.VICTORY_WINDOW_TAILS          = $env:VICTORY_EXP_WINDOW_TAILS }
if ($env:VICTORY_EXP_UPLOAD_AHEAD)    { $settings.VICTORY_UPLOAD_AHEAD          = $env:VICTORY_EXP_UPLOAD_AHEAD }
if ($env:VICTORY_EXP_EARLY_TEXTURES_MS) { $settings.VICTORY_EARLY_TEXTURES_MS    = $env:VICTORY_EXP_EARLY_TEXTURES_MS }
if ($env:VICTORY_EXP_DYNAMIC_SLOTS_CAPPED) { $settings.VICTORY_DYNAMIC_SLOTS_CAPPED = $env:VICTORY_EXP_DYNAMIC_SLOTS_CAPPED }

# 2026-12-02: upscaler-path A/B. The title has two ways to reach its output:
#   * its own temporal pass (renderer 6, VICTORY_OWN_UPSCALER=1) -- what the
#     low-VRAM table asks for. Its scene scale is patched through
#     VICTORY_RENDER_SCALE and it asserts at 0.75 and above on this build.
#   * its FidelityFX path (renderer 7) with DLSS taking the dispatches
#     (VICTORY_DLSS=1). VICTORY_DLSS_MODE picks the scene ratio, and "dlaa"
#     is 1.0 -- i.e. a native-size scene, which the own-pass path cannot do.
# These knobs exist so a test can switch paths without editing the table.
if ($env:VICTORY_EXP_DLSS)          { $settings.VICTORY_DLSS           = $env:VICTORY_EXP_DLSS }
if ($env:VICTORY_EXP_DLSS_MODE)     { $settings.VICTORY_DLSS_MODE      = $env:VICTORY_EXP_DLSS_MODE }
if ($env:VICTORY_EXP_OWN_UPSCALER)  { $settings.VICTORY_OWN_UPSCALER   = $env:VICTORY_EXP_OWN_UPSCALER }
if ($env:VICTORY_EXP_STREAMLINE)    { $settings.VICTORY_STREAMLINE_PRESENT = $env:VICTORY_EXP_STREAMLINE }
# The FidelityFX path without DLSS taking its dispatches: same renderer-7
# patch, the title's own FSR upscales. Useful on its own (it is the only path
# that accepts a scene scale at or above 0.75 on this build).
if ($env:VICTORY_EXP_FSR_PATH)      { $settings.VICTORY_FSR_PATH       = $env:VICTORY_EXP_FSR_PATH }

# 2026-12-02 22:55: frame generation, two flavours and only one fits this GPU.
#   VICTORY_FRAMEGEN=1     DLSS Frame Generation (Streamline). Needs the
#                          optical-flow hardware of RTX 40/50; on this 3050
#                          (Ampere) the feature is not supported, so it would
#                          only log a warning and show nothing.
#   VICTORY_FSR_FRAMEGEN=1 AMD FSR 3 frame interpolation on our swap chain --
#                          the project's fallback for exactly this case. It
#                          needs DLSS for the upscaling (without it the title
#                          stops at +0x2219650) and the line of submissions
#                          (VICTORY_THIN=1, already in the table below).
# Both are SETTINGS-table values, so a plain `set VICTORY_...` in a .cmd is
# overwritten when the table is injected; these EXP names are the A/B entry.
if ($env:VICTORY_EXP_FRAMEGEN)          { $settings.VICTORY_FRAMEGEN      = $env:VICTORY_EXP_FRAMEGEN }
if ($env:VICTORY_EXP_FSR_FRAMEGEN)      { $settings.VICTORY_FSR_FRAMEGEN  = $env:VICTORY_EXP_FSR_FRAMEGEN }
if ($env:VICTORY_EXP_FRAMEGEN_X)        { $settings.VICTORY_FRAMEGEN_X    = $env:VICTORY_EXP_FRAMEGEN_X }

# 2026-12-02 23:05: FSR 3 frame generation counts what it shows through the
# SAME switch DLSS Frame Generation uses (VICTORY_FRAMEGEN_X, read by
# streamline::framegen_times), and 0 there means "ready but off until the F1
# menu asks". The table above carries 0, so asking only for FSR frame
# generation left AMD's interpolation off with no warning at all: fsr.rs asks
# framegen_wanted() first, gets 0, and returns before it ever makes its
# context -- the caption then has no "(frame gen ...)" and nothing is logged.
# FSR 3 shows 2 for any of 2..6, so 2 is the value it wants.
if ($settings.VICTORY_FSR_FRAMEGEN -eq '1' -and $settings.VICTORY_FRAMEGEN_X -eq '0') {
    $settings.VICTORY_FRAMEGEN_X = '2'
}

# 2026-12-02: the two upscaler paths are mutually exclusive, and they fight
# over the same title constant (0x28f1e7e: the own pass's scene scale, which
# prepare_upscaler also checks). Leaving the low-VRAM 0.5 in place while
# VICTORY_DLSS=1 makes the loader refuse its own patch ("unexpected upscaler
# scale") and the run silently falls back to the own pass at 0.5 -- that is
# the "scale=0.5" banner seen on the first DLSS test. So DLSS on means no
# VICTORY_RENDER_SCALE at all: the FidelityFX path's quality mode picks the
# scene size (quality = 2/3 = 1280x720 inside a 1920x1080 output).
if ($settings.VICTORY_DLSS -eq '1' -or $settings.VICTORY_FSR_PATH -eq '1') {
    $settings.Remove('VICTORY_RENDER_SCALE')
    $settings.VICTORY_OWN_UPSCALER = '0'
    if (-not $settings.VICTORY_STREAMLINE_DIR) {
        foreach ($c in @(
            $env:STREAMLINE_DIR,
            (Join-Path $PSScriptRoot 'nvidia-sdk\Streamline\bin\x64'),
            (Join-Path (Split-Path $PSScriptRoot) 'nvidia-sdk\Streamline\bin\x64'),
            'C:\Program Files\NVIDIA Corporation\Streamline\bin\x64'
        )) {
            if ($c -and (Test-Path -LiteralPath (Join-Path $c 'sl.interposer.dll'))) {
                $settings.VICTORY_STREAMLINE_DIR = (Resolve-Path -LiteralPath $c).Path
                break
            }
        }
    }
    # DLSS asked for but not installable: do not fall through to the 0.5
    # own-pass picture (that is the "DLSS test ran at 960x540" trap). Stay on
    # the FidelityFX path at the same mode, which needs no NVIDIA files and
    # still renders the scene at the asked ratio.
    if ($settings.VICTORY_DLSS -eq '1' -and -not $settings.VICTORY_STREAMLINE_DIR) {
        Write-Host "DLSS asked for, but no sl.interposer.dll was found: using the title's FidelityFX path at the same mode." -ForegroundColor Yellow
        $settings.VICTORY_DLSS = '0'
        $settings.VICTORY_STREAMLINE_PRESENT = '0'
        $settings.VICTORY_FSR_PATH = '1'
    }
}

# OPTIONAL experiment -- OFF by default. KEEP_SNAPSHOTS=1 saves ~1,050 MB of
# snapshot copying per frame, BUT shadow.rs::relay() is gated on !keeps(), so
# enabling it silently turns off RELAY=2 (the verified landing path), and the
# source warns a kept snapshot can be written back over newer title data.
# That is exactly the "optimisation backfire" the brief warns about, and it
# is why the full switch is not folded into the baseline. Try it only with a
# small resident budget: 96 MB vs the 256 MB default and the 768 MB that
# once ran the PC out of memory in 27 s. Enable with
#     set VICTORY_TRY_SNAPSHOTS=1
# before launching PLAY_AUTHOR.cmd; remove the variable to go back.
if ($env:VICTORY_TRY_SNAPSHOTS -eq '1') {
    $settings.VICTORY_KEEP_SNAPSHOTS = '1'
    $settings.VICTORY_KEEP_SNAPSHOTS_MB = '96'
}

if ($Build -eq 'auto') {
    $relPath = Join-Path $PSScriptRoot '..\target\release\victory.exe'
    $diagPath = Join-Path $PSScriptRoot '..\target\diag\victory.exe'
    if (Test-Path $relPath) { $Build = 'release' } elseif (Test-Path $diagPath) { $Build = 'diag' } else { $Build = 'release' }
}

if ($Build -eq 'diag' -and -not $settings.ContainsKey('VICTORY_D3D12_DRED')) {
    $settings.VICTORY_D3D12_DRED = 'faults'
}

$victory = Join-Path $PSScriptRoot 'victory.exe'   # relocated: exe sits next to this script
if (-not (Test-Path $victory)) { Write-Host "No $victory. Build it first."; return }
if (-not (Test-Path $Exe)) { Write-Host "No $Exe."; return }
$disp = if ($settings.VICTORY_DISPLAY_MODE) { $settings.VICTORY_DISPLAY_MODE } else { 'default' }
# The banner must not print VICTORY_RENDER_SCALE while the DLSS path owns the
# scene size: there is no such value then, and printing 0.5 is what made the
# first DLSS test look like it had run at half size (it had, because the
# setting was still there -- see the block above).
$scaleShown = if ($settings.VICTORY_DLSS -eq '1' -or $settings.VICTORY_FSR_PATH -eq '1') {
    $(if ($settings.VICTORY_DLSS -eq '1') { 'dlss-' } else { 'ffx-' }) + $(if ($settings.VICTORY_DLSS_MODE) { $settings.VICTORY_DLSS_MODE } else { 'quality' })
} elseif ($settings.VICTORY_RENDER_SCALE) { $settings.VICTORY_RENDER_SCALE } else { 'default' }
$upShown = if ($settings.VICTORY_DLSS -eq '1') { 'dlss' } elseif ($settings.VICTORY_FSR_PATH -eq '1') { 'ffx' } elseif ($settings.VICTORY_OWN_UPSCALER -eq '1') { 'own' } elseif ($SeriesX) { 'series-x' } else { 'fsr4' }
Write-Host "VIctory ($Build): NVIDIA VRAM=${vramMb}MB RAM=${ramGb}GB lowVram=$lowVram lowRam=$lowRam display=$disp scale=$scaleShown upscaler=$upShown"

# Say the two sizes in pixels, so "did it really render 720p?" needs no log
# arithmetic. Output is what the swap chain and HUD are; scene is what the
# renderer draws before the upscale.
$outW = 1920; $outH = 1080
if ($disp -match '^(\d+)x(\d+)$') { $outW = [int]$Matches[1]; $outH = [int]$Matches[2] }
$sceneScale = 1.0
if ($settings.VICTORY_DLSS -eq '1' -or $settings.VICTORY_FSR_PATH -eq '1') {
    $sceneScale = switch ($settings.VICTORY_DLSS_MODE) {
        'dlaa' { 1.0 } 'quality' { 2.0/3.0 } 'balanced' { 0.58 } 'performance' { 0.5 } 'ultraperformance' { 1.0/3.0 } default { 2.0/3.0 }
    }
} elseif ([double]::TryParse([string]$settings.VICTORY_RENDER_SCALE, [ref]$sceneScale)) { }
Write-Host ("resolution: output {0}x{1}, scene {2}x{3} (x{4:0.####})" -f `
    $outW, $outH, [int][Math]::Round($outW * $sceneScale), [int][Math]::Round($outH * $sceneScale), $sceneScale) -ForegroundColor Cyan

# The texture staging budget is the knob being A/B tested, so print the value
# this run really got -- it comes from the table above or from the caller's
# environment, and guessing which one won has cost several test cycles already.
Write-Host ("texture stage: {0} MB per frame, {1} ms per frame" -f `
    $settings.VICTORY_TEXTURE_STAGE_MB, $settings.VICTORY_TEXTURE_STAGE_MS) -ForegroundColor Cyan

# Frame generation is an A/B knob too, and a silent one when the GPU or a DLL
# says no: print what this run asked for, and which flavour.
$fgShown = if ($settings.VICTORY_FSR_FRAMEGEN -eq '1') { 'fsr3 2x (FidelityFX interpolation on our swap chain)' }
           elseif ($settings.VICTORY_FRAMEGEN -eq '1') { "dlss $($settings.VICTORY_FRAMEGEN_X)x" }
           else { 'off' }
Write-Host ("frame gen: {0}" -f $fgShown) -ForegroundColor Cyan

if ($SmoothMotion) {
    $sm = Join-Path (Split-Path $victory) 'victory_sm.exe'
    if (-not (Test-Path $sm) -or (Get-Item $sm).LastWriteTime -lt (Get-Item $victory).LastWriteTime) {
        Copy-Item $victory $sm -Force
    }
    $victory = $sm
}

$paths = 'VICTORY_CONFIG', 'VICTORY_GAME_DIR', 'VICTORY_CACHE_DIR', 'VICTORY_DATA_DIR'
# Enumerate through .NET rather than the Env: provider: Get-ChildItem Env:
# throws "an item with the same key has already been added" when the process
# environment holds the same name in two cases (HTTP_PROXY/http_proxy on some
# setups), which silently skipped this whole cleanup and left stale settings.
$stale = @([System.Environment]::GetEnvironmentVariables().Keys | Where-Object { $_ -like 'VICTORY_*' -and $_ -notin $paths })
foreach ($k in $stale) { Remove-Item "Env:$k" }
foreach ($k in $settings.Keys) { Set-Item "Env:$k" $settings[$k] }

$Exe = (Resolve-Path $Exe).Path
$runArgs = @('run', $Exe, '--execute')
if (-not $SeriesX) { $runArgs += @('--console', 'series-s') }

Push-Location $PSScriptRoot   # victory.toml is looked for here (same dir as the script)
try {
    if ($Log) { & $victory @runArgs *> $Log } else { & $victory @runArgs }
} finally { Pop-Location }
