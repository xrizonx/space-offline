@echo off
setlocal
py -3 -I "%~dp0tools\windows\client_setup.py" %*
set "RESULT=%errorlevel%"
if "%~1"=="" pause
exit /b %RESULT%
