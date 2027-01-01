@echo off
rem Reads what hardware this PC has and saves it to hardware-report.txt.
rem It changes nothing. No serial numbers, network addresses or user names.
cd /d "%~dp0"
set R=hardware-report.txt
echo NovaOS hardware check > %R%
echo Firmware: %firmware_type% >> %R%
powershell -NoProfile -Command "'== Computer'; Get-CimInstance Win32_ComputerSystem | Format-List Manufacturer,Model,TotalPhysicalMemory" >> %R%
powershell -NoProfile -Command "'== Processor'; Get-CimInstance Win32_Processor | Format-List Name,NumberOfCores,NumberOfLogicalProcessors,VirtualizationFirmwareEnabled" >> %R%
powershell -NoProfile -Command "'== Secure Boot'; (Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\SecureBoot\State' -ErrorAction SilentlyContinue).UEFISecureBootEnabled" >> %R%
powershell -NoProfile -Command "'== Disks'; Get-PhysicalDisk | Format-Table FriendlyName,BusType,MediaType,Size -AutoSize" >> %R%
powershell -NoProfile -Command "'== Graphics'; Get-CimInstance Win32_VideoController | Format-List Name,CurrentHorizontalResolution,CurrentVerticalResolution" >> %R%
powershell -NoProfile -Command "'== Network'; Get-CimInstance Win32_NetworkAdapter -Filter 'PhysicalAdapter=True' | Format-Table Name -AutoSize -Wrap" >> %R%
powershell -NoProfile -Command "'== Sound'; Get-CimInstance Win32_SoundDevice | Format-Table Name -AutoSize -Wrap" >> %R%
powershell -NoProfile -Command "'== Keyboard and mouse'; Get-PnpDevice -Class Keyboard,Mouse -PresentOnly | Select-Object Class,FriendlyName,@{n='Bus';e={$_.InstanceId.Split('\')[0]}} | Format-Table -AutoSize" >> %R%
powershell -NoProfile -Command "'== Battery'; @(Get-CimInstance Win32_Battery).Count" >> %R%
powershell -NoProfile -Command "'== QEMU installed'; Test-Path 'C:\Program Files\qemu\qemu-system-x86_64.exe'" >> %R%
echo.
echo Done. The report is in %~dp0%R%
pause
