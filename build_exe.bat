@echo off
chcp 65001 >nul
cd /d "%~dp0"
set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
cargo build --release
if %ERRORLEVEL% NEQ 0 (
  echo Build that bai!
  pause
  exit /b %ERRORLEVEL%
)
if not exist ".\dist" mkdir ".\dist"
copy /y ".\target\release\BingAutoSearch.exe" ".\dist\BingAutoSearch.exe" >nul
if %ERRORLEVEL% NEQ 0 (
  echo Hay dong BingAutoSearch.exe truoc khi copy!
  pause
  exit /b %ERRORLEVEL%
)
echo.
echo Da build xong dist\BingAutoSearch.exe!
pause
