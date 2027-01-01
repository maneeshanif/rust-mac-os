@echo off
rem Puts this folder on GitHub as a PRIVATE repository named rust-mac-os.
cd /d "%~dp0"
set "PATH=%PATH%;C:\Program Files\Git\cmd;C:\Program Files\GitHub CLI"
where git >nul 2>nul || (echo Git is not installed. Get it from https://git-scm.com & pause & exit /b 1)
where gh >nul 2>nul || (echo GitHub CLI is not installed. Get it from https://cli.github.com & pause & exit /b 1)
gh auth status >nul 2>nul || gh auth login --web --git-protocol https
gh auth setup-git || (pause & exit /b 1)
if not exist .git git init -b main
git add -A
git commit -m "NovaOS 0.9: signed apps, backup and restore, recovery mode, firewall, Trash restore, magnifier and high contrast"
git remote get-url origin >nul 2>nul && (git push -u origin main) || (gh repo create rust-mac-os --private --source . --remote origin --push)
if errorlevel 1 (echo. & echo Push failed. Read the message above.) else (echo. & echo Done. Code is on GitHub.)
pause
