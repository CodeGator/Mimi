@echo off
rem Undoes tools\autofill-try.cmd: removes the helper's registration and the scratch vault.
rem Close the Mimi it started, and remove the extension in chrome://extensions, yourself.
setlocal
cd /d "%~dp0.."
powershell -NoProfile -ExecutionPolicy Bypass -File tools\autofill-dev.ps1 -Remove
if exist "%TEMP%\mimi-autofill-try" rmdir /s /q "%TEMP%\mimi-autofill-try"
echo Done.
