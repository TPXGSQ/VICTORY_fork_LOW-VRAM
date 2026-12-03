HOW TO USE THESE LAUNCHERS
==========================

Everything in this folder goes INTO your game folder, next to the game's own
executable, together with victory.exe:

    <your game folder>\
        game_scarlett_master.exe            <- your own copy (any name works)
        victory.exe                         <- this project's build
        bindings.ini                        <- from the repository root
        play-author.ps1                     <- this folder
        1920x1080_DLSS_质量.cmd          <- this folder (720p scene)
        1920x1080_DLSS_性能.cmd      (540p scene)
        1920x1080_DLSS_超级性能.cmd (360p scene)
        1920x1080_DLSS_超级性能_无帧生成.cmd (A/B baseline, no interpolation)
        2560x1440_DLSS_性能.cmd      (Series X 1440p, verification only)
        2560x1440_DLSS_超级性能.cmd (Series X 1440p, 480p scene)
        fidelityfx\                         <- two AMD DLLs, for FSR 3 frame gen
        nvidia-sdk\Streamline\bin\x64\      <- the Streamline DLLs, for DLSS

The name is OUTPUT RESOLUTION + DLSS PRESET; the scene size that preset
implies is in brackets. Every preset except the NOFG baseline has AMD FSR 3
frame generation on (one generated frame between each two rendered ones).

If your executable is not named game_scarlett_master.exe, drag it onto the
.cmd once, or edit the GAME_EXE line inside.

WHICH ONE
  1920x1080_DLSS_超级性能   360p scene, highest frame rate, softest
                                     picture, the pick on a 4 GB card
  1920x1080_DLSS_性能         540p scene, the middle ground
  1920x1080_DLSS_质量             720p scene, sharpest, slowest
  1920x1080_DLSS_超级性能_无帧生成  same as the first, no interpolation
                                     (A/B baseline; frame gen is off on purpose)
  2560x1440_DLSS_性能          Series X 1440p output, 720p scene.
                                     3.7 fps on a 4 GB card -- verification
                                     only, not playable there
  2560x1440_DLSS_超级性能    Series X 1440p output, 480p scene.
                                     3.9 fps: the 1440p output is the limit

GETTING IN
  Click once on the game picture, then press Enter (or Space) every 1-2
  seconds until the world loads -- about ten presses over ~75 s. The menus
  swallow a key while a screen is still fading in, and the keyboard is ignored
  entirely while the game window is not in front.

BEFORE THE FIRST START
  NVIDIA Control Panel (or NVIDIA App) -> Manage 3D settings ->
  Program Settings -> victory.exe -> DLSS model preset =
  "Use the 3D application setting", and every DLSS Override switch OFF.
  See ../docs/DLSS-MODEL-PRESET.md for why; the short version is 0xBAD00005
  and a black picture.

These launchers do not write log files. The first start translates shaders and
is slow on purpose; see the repository README.
