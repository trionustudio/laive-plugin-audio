$InstallDir = Split-Path -Parent $MyInvocation.MyCommand.Path

Get-Process -Name "laive-server" -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep -Milliseconds 300

try {
    Start-Process regsvr32 -ArgumentList "/u /s `"$InstallDir\LaiveAudioASIO.dll`"" -Verb RunAs -Wait
} catch {}

try {
    Start-Process cmd.exe -ArgumentList '/c netsh advfirewall firewall delete rule name="Laive Audio Driver"' -Verb RunAs -Wait -WindowStyle Hidden
} catch {}
Remove-Item -Force -ErrorAction SilentlyContinue (Join-Path $env:USERPROFILE "Desktop\Laive Audio Driver.lnk")
Remove-Item -Force -ErrorAction SilentlyContinue (Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\Laive Audio Driver.lnk")
Remove-Item -Recurse -Force -ErrorAction SilentlyContinue "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\LaiveAudioDriver"

Start-Process cmd.exe -ArgumentList "/c timeout /t 2 >nul & rmdir /s /q `"$InstallDir`"" -WindowStyle Hidden
