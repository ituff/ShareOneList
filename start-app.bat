@echo off
setlocal
cd /d "%~dp0tauri-app" || exit /b 1
echo [start-app] Starting Tauri and Trunk...
call npm start
if errorlevel 1 (
    echo [start-app] Check the Rust toolchain, npm dependencies and availability of port 1420.
    pause
    exit /b 1
)
