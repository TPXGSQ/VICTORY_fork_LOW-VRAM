HOW TO USE THESE LAUNCHERS
==========================

Everything in this folder goes INTO your game folder, next to the game's own
executable, together with victory.exe:

    <your game folder>\
        game_scarlett_master.exe        <- your own copy (any name works)
        victory.exe                     <- this project's build
        bindings.ini                    <- from the repository root
        play-author.ps1                 <- this folder
        PLAY_360P_DLSS.cmd              <- this folder
        PLAY_360P_DLSS_NOFG.cmd
        PLAY_540P_DLSS.cmd
        PLAY_720P_DLSS.cmd
        fidelityfx\                     <- two AMD DLLs, DLSS frame-gen fallback
        nvidia-sdk\Streamline\bin\x64\  <- the Streamline DLLs, for DLSS

If your executable is not named game_scarlett_master.exe, drag it onto the
.cmd once, or edit the GAME_EXE line inside.

WHICH ONE
  360p + frame generation  sharpest frame rate, softest picture, +input lag
  360p                     same scene size, no interpolation (A/B baseline)
  540p                     960x540 -> 1080p, the usual pick on a 4 GB card
  720p                     1280x720 -> 1080p, sharpest, slowest

BEFORE THE FIRST START
  NVIDIA Control Panel (or NVIDIA App) -> Manage 3D settings ->
  Program Settings -> victory.exe -> DLSS model preset =
  "Use the 3D application setting", and every DLSS Override switch OFF.
  See ../docs/DLSS-MODEL-PRESET.md for why; the short version is 0xBAD00005
  and a black picture.

Logs land in VIctoryData\fork\logs. The first start translates shaders and is
slow on purpose; see the repository README.
