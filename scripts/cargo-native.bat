@echo off
setlocal
cd /d "%~dp0.."
node scripts\cargo-native.cjs %*
exit /b %errorlevel%
