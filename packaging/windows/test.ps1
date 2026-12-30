# Installs the program as a user would, chooses an app for a key, presses keys, takes pictures and removes it again.
# It is for GitHub's machines. On your own PC it would replace your shortcuts.
$ErrorActionPreference = "Stop"
$app = "$env:LOCALAPPDATA\Programs\PadCuts\padcuts.exe"
$run = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run"
function Check($what, $ok) { if ($ok) { "ok    $what" } else { throw "WRONG $what" } }
function Wait($what, $ready) { for ($i = 0; $i -lt 100 -and !(& $ready); $i++) { Start-Sleep -Milliseconds 200 }; Check $what (& $ready) }
function Installer($file) { (Start-Process $file -ArgumentList "/VERYSILENT", "/SUPPRESSMSGBOXES" -PassThru).WaitForExit() } # -Wait would also wait for the program it starts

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
Check "it is installed" (Test-Path $app)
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

Installer (Get-Item dist\*-setup.exe).FullName # an update, while it runs
Start-Sleep 2
Check "it listens again after an update" (@(Get-Process padcuts).Count -eq 1)
Installer "$env:LOCALAPPDATA\Programs\PadCuts\unins000.exe"
for ($i = 0; $i -lt 60 -and (Test-Path $app); $i++) { Start-Sleep -Milliseconds 500 } # the last part of it runs in another process
Start-Sleep 2
Check "it is removed" (!(Test-Path $app) -and !(Get-Process padcuts -ErrorAction Ignore))
Check "it no longer starts with Windows" (!(Get-ItemProperty $run)."PadCuts")
Check "the shortcuts are kept" (Test-Path $keys)
