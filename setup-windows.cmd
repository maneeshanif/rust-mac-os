@echo off
rem One-time setup: installs the QEMU virtual machine, then boots NovaOS.
cd /d "%~dp0"
if not exist "C:\Program Files\qemu\qemu-system-x86_64.exe" winget install -e --id SoftwareFreedomConservancy.QEMU
call run-windows.cmd
