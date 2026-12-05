@echo off
setlocal
powershell.exe -NoLogo -NoProfile -File "%~dp0tools\windows\Setup-Build.ps1" %*
exit /b %errorlevel%
