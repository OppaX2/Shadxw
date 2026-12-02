@echo off
setlocal
title Shadxw - Update and Icon Refresh
powershell.exe -NoLogo -NoProfile -ExecutionPolicy Bypass -File "%~dp0Refresh-Shadxw-Icon-and-Loaders.ps1"
echo.
echo [Shadxw] Vorgang beendet.
pause
endlocal
