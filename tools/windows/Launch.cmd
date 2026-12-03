@echo off
setlocal
py -3 -I "%~dp0launcher.py"
if errorlevel 1 pause
