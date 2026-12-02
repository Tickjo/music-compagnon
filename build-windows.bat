@echo off
REM Compile Music Compagnon sous Windows (Rust requis : https://rustup.rs).
cargo test --release || exit /b 1
cargo build --release || exit /b 1
echo.
echo Executable : target\release\music-compagnon.exe
