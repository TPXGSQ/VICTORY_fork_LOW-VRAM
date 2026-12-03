@echo off
chcp 936 >nul 2>&1
setlocal
title VICTORY_fork_LOW VRAM - 2560x1440 输出, DLSS 性能档 (720p 场景), FSR 3 帧生成
cd /d "%~dp0"

set "GAME_EXE=%~dp0game_scarlett_master.exe"
if not "%~1"=="" set "GAME_EXE=%~1"

if not exist "%GAME_EXE%" (
    echo.
    echo [X] Game executable not found:
    echo     %GAME_EXE%
    echo     Drag your game's .exe onto this file, or edit GAME_EXE in it.
    echo.
    pause
    exit /b 1
)
if not exist "%~dp0play-author.ps1" (
    echo [X] play-author.ps1 has to sit next to this file.
    pause
    exit /b 1
)

"%SystemRoot%\System32\tasklist.exe" /FI "IMAGENAME eq victory.exe" 2>nul | "%SystemRoot%\System32\find.exe" /I "victory.exe" >nul
if not errorlevel 1 (
    echo Another victory.exe is already running. Close it first.
    pause
    exit /b 1
)

if not defined VICTORY_CACHE_DIR set "VICTORY_CACHE_DIR=%~dp0VIctoryData\fork\cache"
if not defined VICTORY_DATA_DIR  set "VICTORY_DATA_DIR=%~dp0VIctoryData\fork\data"
if not exist "%~dp0VIctoryData\fork\logs"  mkdir "%~dp0VIctoryData\fork\logs" 2>nul
if not exist "%VICTORY_CACHE_DIR%"          mkdir "%VICTORY_CACHE_DIR%"         2>nul
if not exist "%VICTORY_DATA_DIR%"           mkdir "%VICTORY_DATA_DIR%"          2>nul
set "LOGFILE=%~dp0VIctoryData\fork\logs\last-2560x1440-dlss-performance.txt"

rem 2560x1440 output through the Series X profile. Series S fixes its picture
rem at 1920x1080; -Native1440p patches the Series X 3840x2160 output down to a
rem 2560x1440 SDR one, so no 4K pass runs at all.
rem Scene at DLSS performance: 1280x720, the preset's ratio of 2560x1440.
set "VICTORY_EXP_DLSS=1"
set "VICTORY_EXP_DLSS_MODE=performance"

rem Frame generation: AMD FSR 3 interpolation on our swap chain (no DLSS-G
rem hardware on this Ampere card). Needs DLSS upscaling, which this has.
set "VICTORY_EXP_FSR_FRAMEGEN=1"
set "VICTORY_EXP_FRAMEGEN_X=2"

echo ==========================================================================
echo  VICTORY_fork_LOW VRAM : 2560x1440 输出 -^> DLSS 性能档 (1280x720 场景) -^> FSR 3 2x
echo ==========================================================================
echo  BEFORE YOU PLAY: NVIDIA Control Panel (or NVIDIA App)
echo    -^> Manage 3D settings -^> Program Settings -^> victory.exe
echo    -^> "DLSS model preset" = "Use the 3D application setting"
echo       and every DLSS Override switch for this program OFF.
echo  An override makes every NGX evaluation fail with 0xBAD00005 (black).
echo ==========================================================================
echo  exe     : %GAME_EXE%
echo  console : series-x (device type 0x64, Series X memory budgets)
echo  render  : 1280x720 场景 -^> DLSS 性能 -^> 2560x1440 输出
echo  frame   : AMD FSR 3 frame generation 2x
echo  window  : bordered window, the 1440p picture stretched into it
echo  verify  : "display 2560x1440 SDR, scene 1280x720"
echo            log: "DLSS sizes: render [1280x720] -^> output [2560x1440]"
echo  log     : %LOGFILE%
echo ==========================================================================
echo  MEASURED on an RTX 3050 Laptop 4 GB: 3.7 fps rendered (1%% low 2.2,
echo  longest frame 445 ms). This one exists to show the console profile and the
echo  bigger picture working; the playable launcher is the 1080p ultra one.
echo  Native 1440p without DLSS dies with GPU device removed (0x887A0005).
echo ==========================================================================
echo  Do NOT click or drag inside this window (QuickEdit suspends the game).
echo ==========================================================================
echo.

rem The title's own 30 fps is lifted (apps/victory/src/frame_rate.rs):
rem play-author.ps1 asks for VICTORY_FRAME_INTERVAL_MS=0 (no cap), so the
rem title is told "no limit" too and its 33.3 ms pacing is gone.

powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0play-author.ps1" -Exe "%GAME_EXE%" -RenderScale 0.5 -SeriesX -Native1440p -Log "%LOGFILE%" -LogLevel info

echo.
echo === Game exited. Last 30 log lines: ===
powershell -NoProfile -Command "Get-Content -LiteralPath '%LOGFILE%' -Tail 30 -ErrorAction SilentlyContinue"
echo.
pause
endlocal
