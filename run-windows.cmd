@echo off
rem Boots NovaOS in QEMU. Install it first: winget install SoftwareFreedomConservancy.QEMU
cd /d "%~dp0"
set "QEMU=C:\Program Files\qemu\qemu-system-x86_64.exe"
if not exist "%QEMU%" (echo QEMU not found at %QEMU% & pause & exit /b 1)
if not exist nova-disk.img powershell -NoProfile -Command "$f=[IO.File]::Create((Join-Path (Get-Location) 'nova-disk.img'));$f.SetLength(8MB);$f.Close()"
"%QEMU%" -m 256 -cdrom nova-os.iso -boot d -drive file=nova-disk.img,format=raw,index=0,media=disk -nic user,model=e1000 -serial stdio -serial tcp:127.0.0.1:4555,server,nowait
