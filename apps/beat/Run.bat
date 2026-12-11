@echo off
rem TRend Beat. In Windows Terminal it opens a window of its own titled "TRend Beat", started by
rem Windows Terminal itself, so its sound belongs to that window: capture tools that record a
rem window's application audio (OBS "Application Audio Capture", Discord window sharing) pick it up.
rem Without Windows Terminal it runs in this console. Pass a file or a folder and any options, for
rem example:
rem   Run.bat "C:\Users\You\Music"
rem   Run.bat song.mp3 --audio-device "Cable Input"
cd /d "%~dp0"
where wt >nul 2>nul
if %errorlevel%==0 if not "%TREND_BEAT_HERE%"=="1" (
    wt -w new --title "TRend Beat" --suppressApplicationTitle -d "%~dp0." cmd /c "set TREND_BEAT_HERE=1&& cargo run --release -- %* || pause"
    exit /b
)
cargo run --release -- %*
if errorlevel 1 pause
