@echo off
chcp 65001 >nul
cd /d "%~dp0"
".venv\Scripts\pyinstaller.exe" --noconfirm --onefile --noconsole --name BingAutoSearch --collect-all playwright --add-data "ui;ui" bing_search.py
if %ERRORLEVEL% NEQ 0 (
  echo Build that bai!
  pause
  exit /b %ERRORLEVEL%
)
powershell -NoProfile -Command "Compress-Archive -Path '.\dist\BingAutoSearch.exe' -DestinationPath '.\dist\BingAutoSearch.zip' -Force"
echo.
echo Da build xong dist\BingAutoSearch.exe va dist\BingAutoSearch.zip!
pause
