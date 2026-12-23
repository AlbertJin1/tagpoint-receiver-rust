@echo off
REM Scripted uninstall for IT. Asks for administrator permission once unless it
REM already has it. Received files stay. To also keep settings, logs and
REM history, run: uninstall_service.bat --keep-data
if not exist "C:\TagPointService\TagPointTray.exe" (
    echo TagPoint Service isn't installed.
    exit /b 0
)
start "" /wait "C:\TagPointService\TagPointTray.exe" --uninstall --quiet %*
if errorlevel 1 (
    echo Uninstall failed.
    if exist "C:\TagPointService\Logs\last-admin-error.txt" type "C:\TagPointService\Logs\last-admin-error.txt"
    exit /b 1
)
echo TagPoint Service was removed.
