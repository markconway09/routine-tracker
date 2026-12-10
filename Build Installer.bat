@echo off
rem Builds a new version of Daily Streaks after you change the code.
rem The installed app notices it within seconds and offers a one-click Update.
cd /d "%~dp0"
if not exist node_modules\@tauri-apps\cli call npm install
where cargo >nul 2>nul || set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
set "NOTES="
set /p "NOTES=What changed? (optional, shown in the update banner): "
node scripts\release.js "%NOTES%"
if errorlevel 1 (echo. & echo Build failed - see the messages above. & pause & exit /b 1)
echo.
pause
