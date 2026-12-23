@echo off
REM Builds publish\TagPointTray.exe. Needs Node.js 20+ and Rust (MSVC).
setlocal
cd /d "%~dp0"
call npm ci || exit /b 1
call npx tauri build --no-bundle || exit /b 1
if not exist publish mkdir publish
copy /y src-tauri\target\release\TagPointTray.exe publish\ >nul || exit /b 1
copy /y scripts\*.bat publish\ >nul || exit /b 1
echo.
echo Done: %~dp0publish\TagPointTray.exe
