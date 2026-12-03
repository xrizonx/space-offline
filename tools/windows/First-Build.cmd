@echo off
setlocal
rem Manual first native build: no installs, network fetches, or game client.
py -3 -I "%~dp0build.py" --test --smoke --smoke-controls %*
exit /b %errorlevel%
