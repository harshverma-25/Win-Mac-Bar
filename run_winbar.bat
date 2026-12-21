@echo off
setlocal
set "ROOT=%~dp0"
if exist "%ROOT%.venv\Scripts\pythonw.exe" (
  start "" "%ROOT%.venv\Scripts\pythonw.exe" "%ROOT%winbar.py"
) else (
  start "" pythonw.exe "%ROOT%winbar.py"
)
