@echo off
setlocal
"%~dp0out\windows-build\x86_64-pc-windows-msvc\release\eve-launcher.exe" desktop-gui "%~dp0."
if errorlevel 1 pause
