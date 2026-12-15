@echo off
chcp 65001 >nul
cd /d "%~dp0"
if "%~1"=="" (
  start "" ".venv\Scripts\pythonw.exe" bing_search.py
) else (
  ".venv\Scripts\python.exe" bing_search.py %*
  pause
)
