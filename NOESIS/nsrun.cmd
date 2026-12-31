@echo off
setlocal
if not exist "%~dp0target\release\nsrun.exe" (
  echo Run cargo build --release --locked --lib --bins in NOESIS first. 1>&2
  exit /b 2
)
"%~dp0target\release\nsrun.exe" %*
exit /b %errorlevel%
