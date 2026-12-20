@echo off
echo Building WinBar standalone executable...
h:\Project\WinBar\.venv\Scripts\pyinstaller.exe --noconfirm --clean --windowed --name WinBar ^
  --icon assets\winbar.ico ^
  --add-data "assets;assets" ^
  --hidden-import winbar.settings_window ^
  --hidden-import winbar.popups.extras ^
  winbar.py

if exist "%ProgramFiles(x86)%\Inno Setup 6\ISCC.exe" (
  echo Building WinBar Setup installer...
  "%ProgramFiles(x86)%\Inno Setup 6\ISCC.exe" installer\WinBar.iss
  echo Done! Check dist\installer\
) else (
  echo Built dist\WinBar\WinBar.exe! Install Inno Setup 6 to compile WinBar-Setup.exe.
)
pause

