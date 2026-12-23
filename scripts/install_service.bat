@echo off
REM Scripted install for IT. Keep this file next to TagPointTray.exe (and an
REM optional config.json to roll out). Asks for administrator permission once
REM unless it already has it. Exit code 0 means installed and running.
start "" /wait "%~dp0TagPointTray.exe" --install
if errorlevel 1 (
    echo Install failed.
    if exist "C:\TagPointService\Logs\last-admin-error.txt" type "C:\TagPointService\Logs\last-admin-error.txt"
    exit /b 1
)
echo TagPoint Service is installed and running.
