@echo off
setlocal
py -3 -I "%~dp0tools\windows\preview_setup.py"
set "RESULT=%errorlevel%"
pause
exit /b %RESULT%
