# Optional project-local toolchain. Dot-source from the repository root.
if (Test-Path "$PSScriptRoot\.tools\cargo\bin\cargo.exe") {
    $env:CARGO_HOME = "$PSScriptRoot\.tools\cargo"
    $env:RUSTUP_HOME = "$PSScriptRoot\.tools\rustup"
    $env:Path = "$env:CARGO_HOME\bin;$env:Path"
}
if (Test-Path "$PSScriptRoot\.tools\tokens") {
    $env:TIKTOKEN_CACHE_DIR = "$PSScriptRoot\.tools\tokens"
}
$env:PYTHONUTF8 = "1"
$env:Path = "$PSScriptRoot;$env:Path"
