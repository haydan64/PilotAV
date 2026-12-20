# Dot-source from PowerShell when using project-local rustup and WinLibs.
$project = Split-Path -Parent $PSScriptRoot
$tools = Join-Path $project 'target'
$version = '1.90.0'
$hostTarget = 'x86_64-pc-windows-gnu'
$localCompiler = Join-Path $tools "rustup/toolchains/$version-$hostTarget"
if (Test-Path "$localCompiler/bin/rustc.exe") {
    $env:CARGO_HOME = Join-Path $tools 'cargo-home'
    $env:RUSTUP_HOME = Join-Path $tools 'rustup'
    $env:RUSTUP_TOOLCHAIN = "$version-$hostTarget"
    $env:Path = "$env:CARGO_HOME\bin;$localCompiler\lib\rustlib\$hostTarget\bin\self-contained;$env:Path"
    $env:RUSTFLAGS = '-C link-self-contained=yes'
}
if (Test-Path "$tools/mingw64/bin/as.exe") {
    $env:Path = "$tools\mingw64\bin;$env:Path"
}
rustc --version --verbose
