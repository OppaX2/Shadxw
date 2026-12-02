@echo off
setlocal
 title Shadxw - Startup Diagnostics
powershell.exe -NoLogo -NoProfile -ExecutionPolicy Bypass -File "%~dp0Start-Shadxw.ps1"
echo.
echo [Shadxw] Diagnose beendet. Das Fenster bleibt fuer die Kontrolle offen.
pause
endlocal
