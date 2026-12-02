@echo off
setlocal
title VICTORY_fork_LOW VRAM - 960x540 scene, DLSS performance -> 1080p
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
set "LOGFILE=%~dp0VIctoryData\fork\logs\last-console-dlss540.txt"

rem 0.5 = 960x540 inside a 1920x1080 output. In DLSS's own naming that ratio
rem is the PERFORMANCE preset (quality = 2/3 = 1280x720, balanced = 0.58 =
rem about 1114x626, which NGX refuses here because 1114 is not a multiple of
rem 8). Why not 0.45: this build's DLSS takes half the output up to all of it
rem under quality / balanced / performance, plus exactly a third under ultra
rem performance. Anything else is refused at every evaluation (0xbad00005)
rem and the picture goes black.
set "VICTORY_EXP_DLSS=1"

echo ==========================================================================
echo  VICTORY_fork_LOW VRAM : 960x540 -^> DLSS performance -^> 1080p
echo ==========================================================================
echo  BEFORE YOU PLAY: NVIDIA Control Panel (or NVIDIA App)
echo    -^> Manage 3D settings -^> Program Settings -^> victory.exe
echo    -^> "DLSS model preset" = "Use the 3D application setting"
echo       and every DLSS Override switch for this program OFF.
echo  An override makes every NGX evaluation fail with 0xBAD00005 (black).
echo ==========================================================================
echo  exe     : %GAME_EXE%
echo  render  : 960x540 scene -> DLSS performance -> 1920x1080 output
echo  window  : bordered window, caption carries the frame meter
echo  verify  : "resolution: output 1920x1080, scene 960x540"
echo            log: "DLSS sizes: render [960x540] -^> output [1920x1080]"
echo  texture : 192 MB / 250 ms per frame
echo  log     : %LOGFILE%
echo ==========================================================================
echo  No frame generation here: this is the sharpness / stability baseline.
echo  Do NOT click or drag inside this window (QuickEdit suspends the game).
echo ==========================================================================
echo.

powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0play-author.ps1" -Exe "%GAME_EXE%" -RenderScale 0.5 -Log "%LOGFILE%"

echo.
echo === Game exited. Last 30 log lines: ===
powershell -NoProfile -Command "Get-Content -LiteralPath '%LOGFILE%' -Tail 30 -ErrorAction SilentlyContinue"
echo.
pause
endlocal
