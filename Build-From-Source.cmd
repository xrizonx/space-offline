@echo off
setlocal
powershell.exe -NoLogo -NoProfile -File "%~dp0tools\windows\Build-From-Source.ps1" %*
exit /b %errorlevel%
