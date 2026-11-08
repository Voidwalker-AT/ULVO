param(
    [Parameter(Mandatory=$true)]
    [string]$CommandText,
    
    [Parameter(Mandatory=$true)]
    [string]$OutputPath,
    
    [string]$Shell = 'ps51', # 'ps51', 'ps7', 'wt'
    [int]$BufferWidth = 120,
    [int]$BufferHeight = 35,
    [int]$WaitMs = 1500
)

Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Windows.Forms

$signature = @'
[DllImport("user32.dll")]
public static extern bool GetWindowRect(IntPtr hWnd, out RECT lpRect);

[DllImport("user32.dll")]
public static extern bool SetForegroundWindow(IntPtr hWnd);

[DllImport("user32.dll")]
public static extern bool ShowWindow(IntPtr hWnd, int nCmdShow);

[DllImport("user32.dll")]
public static extern IntPtr GetForegroundWindow();

[StructLayout(LayoutKind.Sequential)]
public struct RECT {
    public int Left;
    public int Top;
    public int Right;
    public int Bottom;
}
'@
if (-not ([System.Management.Automation.PSTypeName]'Win32.User32Capture').Type) {
    Add-Type -MemberDefinition $signature -Name "User32Capture" -Namespace "Win32" | Out-Null
}

$psi = [System.Diagnostics.ProcessStartInfo]::new()
$psi.UseShellExecute = $true

$ps5Exe = "$env:SystemRoot\System32\WindowsPowerShell\v1.0\powershell.exe"
$ps7Exe = "C:\Users\hp\scoop\apps\pwsh\current\pwsh.exe"
$wtExe = "C:\Users\hp\AppData\Local\Microsoft\WindowsApps\wt.exe"

$windowTitle = "ULVO_CAPTURE_$(Get-Random)"

$initScript = "
`$host.UI.RawUI.WindowTitle = '$windowTitle'
try {
    `$size = New-Object System.Management.Automation.Host.Size($BufferWidth, $BufferHeight)
    `$host.UI.RawUI.BufferSize = `$size
    `$host.UI.RawUI.WindowSize = `$size
} catch {}
$CommandText
Start-Sleep -Seconds 10
"

switch ($Shell) {
    'ps51' {
        $psi.FileName = $ps5Exe
        $encoded = [Convert]::ToBase64String([System.Text.Encoding]::Unicode.GetBytes($initScript))
        $psi.Arguments = "-NoExit -EncodedCommand $encoded"
    }
    'ps7' {
        $psi.FileName = $ps7Exe
        $encoded = [Convert]::ToBase64String([System.Text.Encoding]::Unicode.GetBytes($initScript))
        $psi.Arguments = "-NoExit -EncodedCommand $encoded"
    }
    'wt' {
        $psi.FileName = $wtExe
        $psi.Arguments = "--title `"$windowTitle`" -d `"E:\Workspace\Active\ULVO`" `"$ps7Exe`" -NoExit -Command `"$CommandText; Start-Sleep -Seconds 10`""
    }
    default {
        throw "Unknown shell: $Shell"
    }
}

$p = [System.Diagnostics.Process]::Start($psi)
Start-Sleep -Milliseconds $WaitMs

# Find window by title or Process MainWindowHandle
$hwnd = [IntPtr]::Zero
$retries = 10
while ($retries -gt 0 -and $hwnd -eq [IntPtr]::Zero) {
    $p.Refresh()
    if ($p.MainWindowHandle -ne [IntPtr]::Zero) {
        $hwnd = $p.MainWindowHandle
        break
    }
    # Also search by title
    $matching = Get-Process | Where-Object { $_.MainWindowTitle -like "*$windowTitle*" }
    if ($matching) {
        $hwnd = $matching[0].MainWindowHandle
        break
    }
    Start-Sleep -Milliseconds 300
    $retries--
}

if ($hwnd -eq [IntPtr]::Zero) {
    # Fallback to foreground window
    $hwnd = [Win32.User32Capture]::GetForegroundWindow()
}

[Win32.User32Capture]::SetForegroundWindow($hwnd) | Out-Null
Start-Sleep -Milliseconds 400

$rect = New-Object Win32.RECT
$res = [Win32.User32Capture]::GetWindowRect($hwnd, [ref]$rect)

$w = [Math]::Max(100, $rect.Right - $rect.Left)
$h = [Math]::Max(100, $rect.Bottom - $rect.Top)

# Clamp to primary screen if needed
$screen = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
$captureX = [Math]::Max(0, [Math]::Min($rect.Left, $screen.Width - 50))
$captureY = [Math]::Max(0, [Math]::Min($rect.Top, $screen.Height - 50))
$captureW = [Math]::Min($w, $screen.Width - $captureX)
$captureH = [Math]::Min($h, $screen.Height - $captureY)

$bmp = New-Object System.Drawing.Bitmap($captureW, $captureH)
$gfx = [System.Drawing.Graphics]::FromImage($bmp)
$gfx.CopyFromScreen($captureX, $captureY, 0, 0, (New-Object System.Drawing.Size($captureW, $captureH)))

$outDir = Split-Path -Parent $OutputPath
if ($outDir -and -not (Test-Path $outDir)) {
    New-Item -ItemType Directory -Path $outDir -Force | Out-Null
}

$bmp.Save($OutputPath, [System.Drawing.Imaging.ImageFormat]::Png)
$gfx.Dispose()
$bmp.Dispose()

# Compute sha256
$fileStream = [System.IO.File]::OpenRead($OutputPath)
$sha = [System.Security.Cryptography.SHA256]::Create()
$hashBytes = $sha.ComputeHash($fileStream)
$fileStream.Dispose()
$sha.Dispose()
$sha256 = ([BitConverter]::ToString($hashBytes)).Replace('-', '').ToLowerInvariant()

# Cleanup process
try {
    if (-not $p.HasExited) {
        Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue
    }
} catch {}

$matching = Get-Process | Where-Object { $_.MainWindowTitle -like "*$windowTitle*" }
foreach ($m in $matching) {
    try { Stop-Process -Id $m.Id -Force -ErrorAction SilentlyContinue } catch {}
}

[PSCustomObject]@{
    Path = $OutputPath
    SHA256 = $sha256
    Shell = $Shell
    PID = $p.Id
    HWND = "0x{0:X}" -f $hwnd.ToInt64()
    WindowRect = "$captureX,$captureY,$captureW,$captureH"
    Length = (Get-Item $OutputPath).Length
    TimestampUtc = (Get-Date).ToUniversalTime().ToString('o')
} | ConvertTo-Json
