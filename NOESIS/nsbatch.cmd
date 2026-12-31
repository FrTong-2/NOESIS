@echo off
setlocal
if not exist "%~dp0target\release\nsbatch.exe" (
  echo Run cargo build --release --locked in NOESIS first. 1>&2
  exit /b 2
)
"%~dp0target\release\nsbatch.exe" %*
exit /b %errorlevel%
