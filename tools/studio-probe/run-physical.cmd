@echo off
setlocal
cd /d "%~dp0"
set /p studio_shell=<studio-shell.txt
if not defined studio_shell exit /b 1
"%~dp0node.exe" probe.mjs --shell "%studio_shell%" --mode physical --allow-input-enumeration --out "%~dp0results\%studio_shell%-physical.json"
set "studio_status=%errorlevel%"
echo.
echo Il rapporto viene salvato nella cartella results della sonda.
pause
exit /b %studio_status%
