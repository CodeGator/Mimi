@echo off
rem Tries browser autofill step 1 in Chrome (docs/autofill.md): builds, registers the helper for
rem this Windows user, and starts Mimi with the autofill pipe on, over a scratch data folder.
rem Undo with tools\autofill-undo.cmd.
setlocal
cd /d "%~dp0.."
cargo build -p mimi-app -p mimi-host || exit /b 1
powershell -NoProfile -ExecutionPolicy Bypass -File tools\autofill-dev.ps1 || exit /b 1
set "SCRATCH=%TEMP%\mimi-autofill-try"
if not exist "%SCRATCH%\vault.enc" cargo run -q -p mimi-core --example seed_demo -- "%SCRATCH%"
set "MIMI_AUTOFILL_KEY_DIR=%CD%\target\autofill-dev\key"
if not exist "%SCRATCH%\config.json" echo {"autofillOn":true}> "%SCRATCH%\config.json"
start "" "%CD%\target\debug\mimi.exe" --data "%SCRATCH%"
echo.
echo Mimi is starting over a scratch vault, not yours. Unlock it with: demo master password
echo In Chrome (chrome://extensions) or Edge (edge://extensions): turn on Developer mode, Load unpacked, choose:
echo   %CD%\extension
echo then click the Mimi icon. It should say "Connected to Mimi".
