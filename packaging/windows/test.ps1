# Installs the program as a user would, opens it, chooses a key, takes a picture and removes it again.
# It is for GitHub's machines. On your own PC it would replace your shortcuts.
$ErrorActionPreference = "Stop"
$app = "$env:LOCALAPPDATA\Programs\PadCuts\padcuts.exe"
$run = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run"
function Check($what, $ok) { if ($ok) { "ok    $what" } else { throw "WRONG $what" } }
function Installer($file) { (Start-Process $file -ArgumentList "/VERYSILENT", "/SUPPRESSMSGBOXES" -PassThru).WaitForExit() } # -Wait would also wait for the program it starts

Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class Mouse {
    public struct Point { public int X, Y; }
    public struct Box { public int Left, Top, Right, Bottom; }
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr window, out Box box);
    [DllImport("user32.dll")] static extern bool SetProcessDPIAware();
    [DllImport("user32.dll")] static extern bool ClientToScreen(IntPtr window, ref Point point);
    [DllImport("user32.dll")] static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] static extern void mouse_event(uint what, int x, int y, uint data, IntPtr more);
    public static void Click(IntPtr window, int x, int y) {
        var at = new Point { X = x, Y = y };
        SetProcessDPIAware(); ClientToScreen(window, ref at); SetCursorPos(at.X, at.Y);
        System.Threading.Thread.Sleep(200); mouse_event(2, 0, 0, 0, IntPtr.Zero); mouse_event(4, 0, 0, 0, IntPtr.Zero);
    }
}
"@

Installer (Get-Item dist\*-setup.exe).FullName
Check "it is installed" (Test-Path $app)
Check "it is in the start menu" (Test-Path "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\PadCuts.lnk")
New-Item -ItemType Directory -Force "$env:APPDATA\padcuts" | Out-Null
"7`tapp`tMicrosoft.Windows.Explorer`tFile Explorer`n1`tscript`tC:\Scripts\backup.ps1`tBackup`n" | Set-Content "$env:APPDATA\padcuts\keys.tsv" -NoNewline

$window = Start-Process $app -PassThru
Start-Sleep 6
Check "the window is open" (!$window.HasExited -and $window.Refresh() -eq $null -and $window.MainWindowHandle -ne 0)
$box, $free = (New-Object Mouse+Box), [System.Windows.Forms.Screen]::PrimaryScreen.WorkingArea
[Mouse]::GetWindowRect($window.MainWindowHandle, [ref]$box) | Out-Null
"      the window: $($box.Left), $($box.Top) to $($box.Right), $($box.Bottom), the screen: $free"
Check "all of it is on the screen" ($box.Left -ge $free.Left -and $box.Top -ge $free.Top -and $box.Right -le $free.Right -and $box.Bottom -le $free.Bottom)
Check "it listens" (@(Get-Process padcuts).Count -eq 2)
Check "it starts with Windows" ((Get-ItemProperty $run)."PadCuts" -eq "`"$app`" background")
[Mouse]::Click($window.MainWindowHandle, 64, 328) # the key 4
Start-Sleep 4
$size = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds.Size
$picture = New-Object System.Drawing.Bitmap $size.Width, $size.Height
[System.Drawing.Graphics]::FromImage($picture).CopyFromScreen(0, 0, 0, 0, $size)
$picture.Save("$PWD\target\picture.png")

Installer (Get-Item dist\*-setup.exe).FullName # an update, while it runs
Start-Sleep 2
Check "it listens again after an update" (@(Get-Process padcuts).Count -eq 1)
Installer "$env:LOCALAPPDATA\Programs\PadCuts\unins000.exe"
for ($i = 0; $i -lt 60 -and (Test-Path $app); $i++) { Start-Sleep -Milliseconds 500 } # the last part of it runs in another process
Start-Sleep 2
Check "it is removed" (!(Test-Path $app) -and !(Get-Process padcuts -ErrorAction Ignore))
Check "it no longer starts with Windows" (!(Get-ItemProperty $run)."PadCuts")
Check "the shortcuts are kept" (Test-Path "$env:APPDATA\padcuts\keys.tsv")
