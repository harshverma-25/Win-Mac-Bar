@echo off
setlocal
set "ROOT=%~dp0"
set "PYI=%ROOT%.venv\Scripts\pyinstaller.exe"
if not exist "%PYI%" set "PYI=pyinstaller"

echo Building WinBar standalone executable from WinBar.spec...
"%PYI%" --noconfirm --clean "%ROOT%WinBar.spec"
if errorlevel 1 (
  echo Build failed!
  pause
  exit /b 1
)

if exist "%ProgramFiles(x86)%\Inno Setup 6\ISCC.exe" (
  echo Building WinBar Setup installer...
  "%ProgramFiles(x86)%\Inno Setup 6\ISCC.exe" "%ROOT%installer\WinBar.iss"
  if errorlevel 1 (
    echo Installer build failed!
    pause
    exit /b 1
  )
  echo Done! Check dist\installer\
) else (
  echo Built dist\WinBar\WinBar.exe! Install Inno Setup 6 to compile WinBar-Setup.exe.
)
pause
