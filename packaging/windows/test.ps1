# Installs the program as a user would, chooses an app for a key, presses keys, takes pictures and removes it again.
# It is for GitHub's machines. On your own PC it would replace your shortcuts.
$ErrorActionPreference = "Stop"
$app = "$env:LOCALAPPDATA\Programs\PadCuts\padcuts.exe"
$run = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run"
function Check($what, $ok) { if ($ok) { "ok    $what" } else { throw "WRONG $what" } }
function Wait($what, $ready) { for ($i = 0; $i -lt 100 -and !(& $ready); $i++) { Start-Sleep -Milliseconds 200 }; Check $what (& $ready) }
function Installer($file) { # -Wait would also wait for the program it starts
    $run = Start-Process $file -ArgumentList "/VERYSILENT", "/SUPPRESSMSGBOXES" -PassThru
    $null = $run.Handle # without this, the code is not known later
    $run.WaitForExit()
    if ($run.ExitCode) { throw "WRONG $file ended with code $($run.ExitCode)" }
}
function IsNew { (Get-FileHash $app).Hash -eq (Get-FileHash target\release\padcuts.exe).Hash }
function InstalledVersion { (Get-ItemProperty "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\{6E0D7C52-3B0B-4C1B-9B0E-5C6B3A5B1F47}_is1" -ErrorAction Ignore).DisplayVersion }
function Remove {
    Installer "$env:LOCALAPPDATA\Programs\PadCuts\unins000.exe"
    for ($i = 0; $i -lt 60 -and (Test-Path $app); $i++) { Start-Sleep -Milliseconds 500 } # the last part of it runs in another process
    Start-Sleep 2
    Check "it is removed" (!(Test-Path $app) -and !(Get-Process padcuts -ErrorAction Ignore))
}

Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class User {
    public struct Point { public int X, Y; }
    public struct Box { public int Left, Top, Right, Bottom; }
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr window, out Box box);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern bool SetProcessDPIAware();
    [DllImport("user32.dll")] static extern bool ClientToScreen(IntPtr window, ref Point point);
    [DllImport("user32.dll")] static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] static extern void mouse_event(uint what, int x, int y, uint data, IntPtr more);
    [DllImport("user32.dll")] static extern void keybd_event(byte key, byte place, uint what, IntPtr more);
    public static void Click(IntPtr window, int x, int y) {
        var at = new Point { X = x, Y = y };
        SetProcessDPIAware(); ClientToScreen(window, ref at); SetCursorPos(at.X, at.Y);
        System.Threading.Thread.Sleep(200); mouse_event(2, 0, 0, 0, IntPtr.Zero); mouse_event(4, 0, 0, 0, IntPtr.Zero);
    }
    public static void Press(byte key, byte place) { // what the key means now, and where it is on the keyboard
        keybd_event(key, place, 0, IntPtr.Zero); System.Threading.Thread.Sleep(50); keybd_event(key, place, 2, IntPtr.Zero);
    }
}
"@
function Picture($name) {
    $size = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds.Size
    $picture = New-Object System.Drawing.Bitmap $size.Width, $size.Height
    [System.Drawing.Graphics]::FromImage($picture).CopyFromScreen(0, 0, 0, 0, $size)
    $picture.Save("$PWD\target\$name.png")
}
trap { Picture "failed"; break }

Installer (Get-Item dist\*-setup.exe).FullName
Check "it is installed" (IsNew)
Check "it is in the start menu" (Test-Path "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\PadCuts.lnk")
New-Item -ItemType Directory -Force "$env:APPDATA\padcuts" | Out-Null
$keys = "$env:APPDATA\padcuts\keys.tsv"
"7`tapp`tMicrosoft.Windows.Explorer`tFile Explorer`n1`tscript`tC:\Scripts\backup.ps1`tBackup`n2`tterminal`techo padcuts-test`tHello`n" | Set-Content $keys -NoNewline

$window = Start-Process $app -PassThru
Start-Sleep 6
Check "the window is open" (!$window.HasExited -and $window.Refresh() -eq $null -and $window.MainWindowHandle -ne 0)
$box, $free = (New-Object User+Box), [System.Windows.Forms.Screen]::PrimaryScreen.WorkingArea
[User]::GetWindowRect($window.MainWindowHandle, [ref]$box) | Out-Null
"      the window: $($box.Left), $($box.Top) to $($box.Right), $($box.Bottom), the screen: $free"
Check "all of it is on the screen" ($box.Left -ge $free.Left -and $box.Top -ge $free.Top -and $box.Right -le $free.Right -and $box.Bottom -le $free.Bottom)
Check "it listens" (@(Get-Process padcuts).Count -eq 2)
$newest = "$env:LOCALAPPDATA\padcuts\newest"
Wait "it asked GitHub for the newest version" { (Test-Path $newest) -and (Get-Content $newest) -match "^\w{64}  padcuts-.*-setup.exe$" }
Check "it starts with Windows" ((Get-ItemProperty $run)."PadCuts" -eq "`"$app`" background")
[User]::Click($window.MainWindowHandle, 64, 328) # the key 4
Start-Sleep 4
Picture "window"

[System.Windows.Forms.SendKeys]::SendWait("notepad")
Start-Sleep 1
[System.Windows.Forms.SendKeys]::SendWait("{ENTER}")
Wait "an app is chosen for 4" { (Get-Content $keys) -match "^4\tapp\t.*notepad" }
Start-Sleep 1 # the program reads the new choice about 40 ms after it was saved
if ([Console]::NumberLock) { [User]::Press(0x90, 0x45) }
Check "NumLock is off" (![Console]::NumberLock)
[User]::Press(0x25, 0x4B) # 4 on the numpad, which is the left arrow now
Wait "4 opens the app" { Get-Process notepad -ErrorAction Ignore | Where-Object MainWindowHandle -ne 0 }
Wait "the app is in front" { (Get-Process notepad).MainWindowHandle -contains [User]::GetForegroundWindow() }
[User]::Press(0x28, 0x50) # 2
Wait "2 opens a terminal" { Get-CimInstance Win32_Process -Filter "Name = 'cmd.exe'" | Where-Object CommandLine -match "echo padcuts-test" }
Start-Sleep 1
Picture "opened"

# The window offers a version that is newer, and installs it
$releases = "$PWD\target\releases"
New-Item -ItemType Directory -Force "$releases\latest\download" | Out-Null
iscc /Qp /DVersion=9.9.9 "/O$releases\download\v9.9.9" packaging\windows\installer.iss
$hash = (Get-FileHash "$releases\download\v9.9.9\padcuts-9.9.9-setup.exe").Hash.ToLower()
"$hash  padcuts-9.9.9-setup.exe`n" | Set-Content "$releases\latest\download\SHA256SUMS" -NoNewline
$server = Start-Process python -ArgumentList "-m", "http.server", "8123", "--bind", "127.0.0.1", "--directory", "`"$releases`"" -PassThru -WindowStyle Hidden
Get-Process notepad -ErrorAction Ignore | Stop-Process -Force
Get-CimInstance Win32_Process -Filter "Name = 'cmd.exe'" | Where-Object CommandLine -match "echo padcuts-test" | ForEach-Object { Stop-Process $_.ProcessId -Force }
Start-Sleep 2
Remove-Item $newest
$env:PADCUTS_RELEASES = "http://127.0.0.1:8123"
$window = Start-Process $app -PassThru
$env:PADCUTS_RELEASES = ""
Wait "it asked for the newest version" { (Test-Path $newest) -and (Get-Content $newest) -match "9\.9\.9" }
Start-Sleep 3
Picture "update"
$old = (Get-Process padcuts).Id
$window.Refresh()
[User]::Click($window.MainWindowHandle, 735, 38) # Update
Wait "the window installs version 9.9.9" { (InstalledVersion) -eq "9.9.9" }
Wait "the window is back" { Get-Process padcuts -ErrorAction Ignore | Where-Object { $_.Id -notin $old -and $_.MainWindowHandle -ne 0 } }
Start-Sleep 3
Picture "updated"
Check "it listens again" (@(Get-Process padcuts).Count -eq 2 -and !(Get-Process padcuts | Where-Object Id -in $old))
Stop-Process $server
Remove
Check "it no longer starts with Windows" (!(Get-ItemProperty $run)."PadCuts")
Check "the shortcuts are kept" (Test-Path $keys)

# From the version that people have to this one, by hand, while the window is open
$github = "https://github.com/javid-guluzada/padcuts/releases/latest/download"
Invoke-WebRequest "$github/SHA256SUMS" -OutFile target\before.txt
$before = (Select-String "padcuts-(.*)-setup.exe" target\before.txt).Matches[0]
Invoke-WebRequest "$github/$($before.Value)" -OutFile "target\$($before.Value)"
Installer "$PWD\target\$($before.Value)"
Check "version $($before.Groups[1].Value) is installed" ((InstalledVersion) -eq $before.Groups[1].Value)
Start-Process $app
Wait "its window is open and it listens" { @(Get-Process padcuts -ErrorAction Ignore).Count -eq 2 }
Start-Sleep 3
Installer (Get-Item dist\*-setup.exe).FullName
Start-Sleep 2
Check "it is this version now" (IsNew)
Check "it listens again after the update" (@(Get-Process padcuts).Count -eq 1)
Remove
