@echo off
rem Serves tools\autofill-testpage on http://localhost:8765/login.html for trying autofill (docs\autofill.md).
rem Close this window (or press Ctrl+C) to stop it.
cd /d "%~dp0autofill-testpage"
echo Open http://localhost:8765/login.html in Chrome. Ctrl+C stops the server.
python -m http.server 8765 --bind 127.0.0.1
