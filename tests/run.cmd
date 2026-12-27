@echo off
rem Double click: every test, then the window waits.
cd /d "%~dp0.."
python tests\all.py %*
pause
