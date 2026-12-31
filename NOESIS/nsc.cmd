@echo off
setlocal
if not exist "%~dp0target\release\nsc.exe" (
  echo Run cargo build --release --locked --lib --bins in NOESIS first. 1>&2
  exit /b 2
)
if /i "%~1"=="native" (
  if exist "%~dp0.tools\cargo\bin\rustc.exe" (
    set "CARGO_HOME=%~dp0.tools\cargo"
    set "RUSTUP_HOME=%~dp0.tools\rustup"
    set "PATH=%~dp0.tools\cargo\bin;%PATH%"
  )
)
"%~dp0target\release\nsc.exe" %*
exit /b %errorlevel%
