@echo off
chcp 936 >nul 2>&1
setlocal
title VICTORY_fork_LOW VRAM - 1920x1080 输出, DLSS 超级性能档 (360p 场景), FSR 3 帧生成
cd /d "%~dp0"

rem ==========================================================================
rem  Put this file (and play-author.ps1, bindings.ini, victory.exe) in your
rem  game folder, next to the game's own executable.
rem  If your executable is not game_scarlett_master.exe, either drag it onto
rem  this .cmd, or set GAME_EXE below.
rem ==========================================================================
set "GAME_EXE=%~dp0game_scarlett_master.exe"
if not "%~1"=="" set "GAME_EXE=%~1"

if not exist "%GAME_EXE%" (
    echo.
    echo [X] Game executable not found:
    echo     %GAME_EXE%
    echo.
    echo     Drag your game's .exe onto this file, or edit GAME_EXE in it.
    echo.
    pause
    exit /b 1
)
if not exist "%~dp0play-author.ps1" (
    echo.
    echo [X] play-author.ps1 has to sit next to this file.
    echo.
    pause
    exit /b 1
)

rem ONE INSTANCE ONLY.
"%SystemRoot%\System32\tasklist.exe" /FI "IMAGENAME eq victory.exe" 2>nul | "%SystemRoot%\System32\find.exe" /I "victory.exe" >nul
if not errorlevel 1 (
    echo.
    echo Another victory.exe is already running. Close it first.
    echo.
    pause
    exit /b 1
)

rem Cache, data and logs stay inside the game folder. Delete the folder to
rem force a full shader translation (that costs a few minutes, once).
if not defined VICTORY_CACHE_DIR set "VICTORY_CACHE_DIR=%~dp0VIctoryData\fork\cache"
if not defined VICTORY_DATA_DIR  set "VICTORY_DATA_DIR=%~dp0VIctoryData\fork\data"
if not exist "%~dp0VIctoryData\fork\logs"  mkdir "%~dp0VIctoryData\fork\logs" 2>nul
if not exist "%VICTORY_CACHE_DIR%"          mkdir "%VICTORY_CACHE_DIR%"         2>nul
if not exist "%VICTORY_DATA_DIR%"           mkdir "%VICTORY_DATA_DIR%"          2>nul
set "LOGFILE=%~dp0VIctoryData\fork\logs\last-1920x1080-dlss-ultra.txt"

rem Scene: 1/3 = 640x360 inside 1920x1080, DLSS's ultra performance preset.
rem NGX takes exactly one third (or 0.5..1.0); anything else is 0xBAD00005.
set "VICTORY_EXP_DLSS=1"

rem Frame generation: VICTORY_FRAMEGEN=1 would be DLSS Frame Generation and
rem needs the optical-flow hardware of RTX 40/50 -- a 3050 is Ampere, so the
rem project's fallback for exactly this case is AMD's FSR 3 interpolation on
rem our own swap chain (VICTORY_FSR_FRAMEGEN=1). It needs DLSS doing the
rem upscaling (this script has it) and the line of submissions
rem (VICTORY_THIN=1, already in the launcher table). Both FidelityFX DLLs sit
rem in .\fidelityfx.
set "VICTORY_EXP_FSR_FRAMEGEN=1"

rem FSR 3 reads its multiplier from VICTORY_FRAMEGEN_X, which the launcher
rem table carries as 0 -- and 0 there means "ready but off until the F1 menu
rem asks". The launcher lifts 0 to 2 for this case; this line says so outright,
rem and FSR 3 shows 2 for any of 2..6.
set "VICTORY_EXP_FRAMEGEN_X=2"

echo ==========================================================================
echo  VICTORY_fork_LOW VRAM : 1920x1080 输出 -^> DLSS 超级性能档 (640x360 场景) -^> FSR 3 2x
echo ==========================================================================
echo  BEFORE YOU PLAY: NVIDIA Control Panel (or NVIDIA App)
echo    -^> Manage 3D settings -^> Program Settings -^> victory.exe
echo    -^> "DLSS model preset" = "Use the 3D application setting"
echo       (Chinese UI: DLSS Model Presets = "Use the 3D application setting"
echo        / "use the 3D application setting"), and every DLSS Override
echo       switch for this program OFF.
echo  Why: an override loads NVIDIA's own Streamline plugins, NGX then asks
echo  every mode for a 1920x1080 render while the scene is 640x360, each
echo  evaluation fails with 0xBAD00005 and the picture goes black.
echo ==========================================================================
echo  exe     : %GAME_EXE%
echo  render  : 640x360 场景 -^> DLSS 超级性能 -^> 1920x1080 输出
echo  frame   : FSR 3 frame generation 2x (VICTORY_FSR_FRAMEGEN=1, X=2)
echo  window  : bordered window, caption carries the frame meter;
echo            set VICTORY_BORDERLESS=1 for a 1:1 1920x1080 frame
echo  verify  : launcher prints "resolution: output 1920x1080, scene 640x360"
echo            and "frame gen: fsr3 2x (...)"; the log shows
echo            "DLSS sizes: render [640x360] -> output [1920x1080]" and
echo            "FSR 3 frame generation: our swap chain is FidelityFX's ..."
echo  texture : 192 MB / 250 ms per frame
echo  log     : %LOGFILE%
echo ==========================================================================
echo  The caption's first number is the rendered rate, the bracketed one what
echo  the display shows. Frame generation needs DLSS upscaling: if the log
echo  says "asked, not available", Streamline is missing and the launcher
echo  falls back to FidelityFX, where frame generation stays off.
echo  Do NOT click or drag inside this window (QuickEdit suspends the game).
echo ==========================================================================
echo.

rem The title's own 30 fps is lifted (apps/victory/src/frame_rate.rs):
rem play-author.ps1 asks for VICTORY_FRAME_INTERVAL_MS=0 (no cap), so the
rem title is told "no limit" too and its 33.3 ms pacing is gone.

powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0play-author.ps1" -Exe "%GAME_EXE%" -RenderScale 0.3333 -Log "%LOGFILE%"

echo.
echo === Game exited. Last 30 log lines: ===
powershell -NoProfile -Command "Get-Content -LiteralPath '%LOGFILE%' -Tail 30 -ErrorAction SilentlyContinue"
echo.
pause
endlocal
