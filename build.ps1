# Build OoT Remake Toolbox on Windows.
# Needs: rustup toolchain stable-x86_64-pc-windows-gnullvm (default) + llvm-mingw in %USERPROFILE%\.llvm-mingw
$lm = "$env:USERPROFILE\.llvm-mingw\llvm-mingw-20261215-ucrt-x86_64\bin"
$env:Path = "$env:USERPROFILE\.cargo\bin;$lm;$env:Path"
Set-Location $PSScriptRoot
cargo build --release @args