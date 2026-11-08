param(
    [string]$SandboxDir = 'E:\Workspace\Active\ULVO\target\sandbox-cli-acceptance-20261108',
    [string]$OutputDir = 'E:\Workspace\Active\ULVO\target\sandbox-cli-acceptance-20261108\evidence\screenshots',
    [string]$ManifestPath = 'E:\Workspace\Active\ULVO\docs\audit\sandbox\SCREENSHOT_MANIFEST.json'
)

$ErrorActionPreference = 'Stop'

Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Windows.Forms

$cs = @"
using System;
using System.Drawing;
using System.IO;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text;
using System.Threading;
using System.Windows.Forms;

public class NativeTerminalCapture {
    [DllImport("user32.dll", SetLastError=true)]
    public static extern IntPtr OpenInputDesktop(uint dwFlags, bool fInherit, uint dwDesiredAccess);
    [DllImport("user32.dll", SetLastError=true)]
    public static extern bool SetThreadDesktop(IntPtr hDesktop);
    [DllImport("user32.dll", SetLastError=true)]
    public static extern bool CloseDesktop(IntPtr hDesktop);

    [DllImport("user32.dll")]
    public static extern bool GetWindowRect(IntPtr hWnd, out RECT lpRect);

    [DllImport("user32.dll")]
    public static extern bool SetForegroundWindow(IntPtr hWnd);

    [DllImport("user32.dll")]
    public static extern bool ShowWindow(IntPtr hWnd, int nCmdShow);

    [StructLayout(LayoutKind.Sequential)]
    public struct RECT {
        public int Left;
        public int Top;
        public int Right;
        public int Bottom;
    }

    public delegate bool EnumWindowsProc(IntPtr hWnd, IntPtr lParam);
    [DllImport("user32.dll")]
    public static extern bool EnumWindows(EnumWindowsProc lpEnumFunc, IntPtr lParam);
    [DllImport("user32.dll", CharSet=CharSet.Auto)]
    public static extern int GetWindowText(IntPtr hWnd, StringBuilder lpString, int nMaxCount);
    [DllImport("user32.dll")]
    public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint lpdwProcessId);

    public static string CaptureTerminal(int pid, string titleSubstr, string outputPath) {
        string jsonResult = "";
        Thread t = new Thread(() => {
            IntPtr hDesk = OpenInputDesktop(0, false, 0x01FF);
            bool ok = SetThreadDesktop(hDesk);
            if (!ok) {
                jsonResult = "{\"status\": \"FAILED_DESKTOP\"}";
                if (hDesk != IntPtr.Zero) CloseDesktop(hDesk);
                return;
            }

            IntPtr targetHwnd = IntPtr.Zero;
            string foundTitle = "";
            uint foundPid = 0;

            // Wait a moment for window to materialize
            for (int retry = 0; retry < 15; retry++) {
                EnumWindows((hWnd, lParam) => {
                    uint p;
                    GetWindowThreadProcessId(hWnd, out p);
                    StringBuilder sb = new StringBuilder(512);
                    GetWindowText(hWnd, sb, 512);
                    string text = sb.ToString();

                    if ((pid > 0 && p == (uint)pid) || (!string.IsNullOrEmpty(titleSubstr) && text.IndexOf(titleSubstr, StringComparison.OrdinalIgnoreCase) >= 0)) {
                        if (text.Length > 0 && !text.Contains("Default IME") && !text.Contains("MSCTFIME UI")) {
                            targetHwnd = hWnd;
                            foundTitle = text;
                            foundPid = p;
                            return false;
                        }
                    }
                    return true;
                }, IntPtr.Zero);

                if (targetHwnd != IntPtr.Zero) break;
                Thread.Sleep(200);
            }

            Rectangle screen = Screen.PrimaryScreen.Bounds;
            int capX = 0, capY = 0, capW = screen.Width, capH = screen.Height;
            string status = "DESKTOP_FALLBACK";

            if (targetHwnd != IntPtr.Zero) {
                SetForegroundWindow(targetHwnd);
                ShowWindow(targetHwnd, 9); // SW_RESTORE
                Thread.Sleep(300);

                RECT r;
                GetWindowRect(targetHwnd, out r);
                int w = Math.Max(100, r.Right - r.Left);
                int h = Math.Max(100, r.Bottom - r.Top);

                capX = Math.Max(0, Math.Min(r.Left, screen.Width - 50));
                capY = Math.Max(0, Math.Min(r.Top, screen.Height - 50));
                capW = Math.Min(w, screen.Width - capX);
                capH = Math.Min(h, screen.Height - capY);
                status = "WINDOW_CAPTURED";
            }

            using (Bitmap bmp = new Bitmap(capW, capH)) {
                using (Graphics g = Graphics.FromImage(bmp)) {
                    g.CopyFromScreen(capX, capY, 0, 0, new Size(capW, capH));
                }
                bmp.Save(outputPath, System.Drawing.Imaging.ImageFormat.Png);
            }

            string hash = ComputeSha256(outputPath);
            jsonResult = string.Format("{{\"status\":\"{0}\",\"hwnd\":\"0x{1:X}\",\"title\":\"{2}\",\"pid\":{3},\"path\":\"{4}\",\"sha256\":\"{5}\",\"rect\":\"{6},{7},{8},{9}\"}}",
                status, targetHwnd.ToInt64(), foundTitle.Replace("\"", "\\\"").Replace("\\", "\\\\"), foundPid,
                outputPath.Replace("\\", "\\\\"), hash, capX, capY, capW, capH);

            if (hDesk != IntPtr.Zero) CloseDesktop(hDesk);
        });

        t.SetApartmentState(ApartmentState.STA);
        t.Start();
        t.Join();
        return jsonResult;
    }

    private static string ComputeSha256(string file) {
        using (FileStream fs = File.OpenRead(file)) {
            using (SHA256 sha = SHA256.Create()) {
                byte[] h = sha.ComputeHash(fs);
                StringBuilder sb = new StringBuilder();
                foreach (byte b in h) sb.Append(b.ToString("x2"));
                return sb.ToString();
            }
        }
    }
}
"@
Add-Type -TypeDefinition $cs -ReferencedAssemblies System.Drawing, System.Windows.Forms

if (-not (Test-Path $OutputDir)) {
    New-Item -ItemType Directory -Path $OutputDir -Force | Out-Null
}

$manifestDir = Split-Path -Parent $ManifestPath
if ($manifestDir -and -not (Test-Path $manifestDir)) {
    New-Item -ItemType Directory -Path $manifestDir -Force | Out-Null
}

$ps5Exe = "$env:SystemRoot\System32\WindowsPowerShell\v1.0\powershell.exe"
$ps7Exe = "C:\Users\hp\scoop\apps\pwsh\current\pwsh.exe"
$wtExe = "C:\Users\hp\AppData\Local\Microsoft\WindowsApps\wt.exe"
$ulvoBin = "$SandboxDir\bin\ulvo.exe"

$scenarios = @(
    @{
        Id = "01_dashboard_powershell51"
        FileName = "01_dashboard_powershell51.png"
        Shell = "PowerShell 5.1"
        Host = "conhost.exe"
        Exe = $ps5Exe
        Env = @{}
        BufferW = 100
        BufferH = 30
        Command = "& '$ulvoBin'"
        Description = "Default compact dashboard in Windows PowerShell 5.1 (ConsoleHost)"
    },
    @{
        Id = "02_grouped_help_powershell51"
        FileName = "02_grouped_help_powershell51.png"
        Shell = "PowerShell 5.1"
        Host = "conhost.exe"
        Exe = $ps5Exe
        Env = @{}
        BufferW = 100
        BufferH = 40
        Command = "& '$ulvoBin' --help"
        Description = "Grouped help screen (5 semantic categories) in Windows PowerShell 5.1"
    },
    @{
        Id = "03_dashboard_powershell7"
        FileName = "03_dashboard_powershell7.png"
        Shell = "PowerShell 7"
        Host = "conhost.exe"
        Exe = $ps7Exe
        Env = @{}
        BufferW = 100
        BufferH = 30
        Command = "& '$ulvoBin'"
        Description = "Default compact dashboard in PowerShell 7 (ConsoleHost)"
    },
    @{
        Id = "04_grouped_help_powershell7"
        FileName = "04_grouped_help_powershell7.png"
        Shell = "PowerShell 7"
        Host = "conhost.exe"
        Exe = $ps7Exe
        Env = @{}
        BufferW = 100
        BufferH = 40
        Command = "& '$ulvoBin' --help"
        Description = "Grouped help screen in PowerShell 7 (ConsoleHost)"
    },
    @{
        Id = "05_dashboard_windows_terminal"
        FileName = "05_dashboard_windows_terminal.png"
        Shell = "PowerShell 7"
        Host = "Windows Terminal (wt.exe)"
        Exe = $wtExe
        Env = @{ "WT_SESSION" = "guid-test-ulvo-session" }
        BufferW = 100
        BufferH = 30
        Command = "& '$ulvoBin'"
        Description = "Unicode dashboard rendered with full Unicode glyphs in Windows Terminal"
    },
    @{
        Id = "06_ansi_colored_output"
        FileName = "06_ansi_colored_output.png"
        Shell = "PowerShell 7"
        Host = "conhost.exe"
        Exe = $ps7Exe
        Env = @{}
        BufferW = 100
        BufferH = 30
        Command = "& '$ulvoBin' --color=always"
        Description = "ANSI 24-bit / 8-bit semantic color styling enabled"
    },
    @{
        Id = "07_ascii_fallback_output"
        FileName = "07_ascii_fallback_output.png"
        Shell = "PowerShell 5.1"
        Host = "conhost.exe"
        Exe = $ps5Exe
        Env = @{}
        BufferW = 100
        BufferH = 30
        Command = "& '$ulvoBin' --ascii --color=always"
        Description = "ASCII fallback mode with ascii status glyphs (*, [+], [-])"
    },
    @{
        Id = "08_narrow_terminal_60col"
        FileName = "08_narrow_terminal_60col.png"
        Shell = "PowerShell 7"
        Host = "conhost.exe"
        Exe = $ps7Exe
        Env = @{}
        BufferW = 60
        BufferH = 35
        Command = "& '$ulvoBin' --help"
        Description = "Dynamic terminal wrapping under constrained 60-column terminal width"
    },
    @{
        Id = "09_error_handling_output"
        FileName = "09_error_handling_output.png"
        Shell = "PowerShell 5.1"
        Host = "conhost.exe"
        Exe = $ps5Exe
        Env = @{}
        BufferW = 100
        BufferH = 25
        Command = "& '$ulvoBin' --nonexistent-flag-test"
        Description = "Error formatting and usage guidance on unrecognized command flags"
    },
    @{
        Id = "10_sandbox_acceptance_verified"
        FileName = "10_sandbox_acceptance_verified.png"
        Shell = "PowerShell 7"
        Host = "conhost.exe"
        Exe = $ps7Exe
        Env = @{}
        BufferW = 100
        BufferH = 30
        Command = "& '$ulvoBin' status"
        Description = "Qualified status output under verified sandbox deployment"
    }
)

$results = @()

foreach ($sc in $scenarios) {
    Write-Host "Capturing scenario: $($sc.Id)..." -ForegroundColor Cyan
    $outPath = Join-Path $OutputDir $sc.FileName
    $titleTag = "ULVO_TEST_$($sc.Id)"

    $psi = [System.Diagnostics.ProcessStartInfo]::new()
    $psi.UseShellExecute = $true

    $cmdWrapped = "
`$host.UI.RawUI.WindowTitle = '$titleTag'
`$env:ULVO_CONFIG_ROOT = '$($SandboxDir.Replace('\', '/'))/config'
`$env:ULVO_VAULT_ROOT = '$($SandboxDir.Replace('\', '/'))/vault'
"
    foreach ($k in $sc.Env.Keys) {
        $cmdWrapped += "`$env:$k = '$($sc.Env[$k])'`n"
    }

    $cmdWrapped += "
try {
    `$size = New-Object System.Management.Automation.Host.Size($($sc.BufferW), $($sc.BufferH))
    `$host.UI.RawUI.BufferSize = `$size
    `$host.UI.RawUI.WindowSize = `$size
} catch {}
Clear-Host
$($sc.Command)
Start-Sleep -Seconds 12
"

    $proc = $null
    if ($sc.Host -like "*Windows Terminal*") {
        $psi.FileName = $wtExe
        $encoded = [Convert]::ToBase64String([System.Text.Encoding]::Unicode.GetBytes($cmdWrapped))
        $psi.Arguments = "--title `"$titleTag`" -d `"$SandboxDir`" `"$ps7Exe`" -NoExit -EncodedCommand $encoded"
        $proc = [System.Diagnostics.Process]::Start($psi)
    } else {
        $psi.FileName = $sc.Exe
        $encoded = [Convert]::ToBase64String([System.Text.Encoding]::Unicode.GetBytes($cmdWrapped))
        $psi.Arguments = "-NoExit -EncodedCommand $encoded"
        $proc = [System.Diagnostics.Process]::Start($psi)
    }

    Start-Sleep -Milliseconds 1500

    $capJson = [NativeTerminalCapture]::CaptureTerminal($proc.Id, $titleTag, $outPath)
    $capObj = $capJson | ConvertFrom-Json

    # Clean up spawned process
    try {
        if ($proc -and -not $proc.HasExited) {
            Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue
        }
    } catch {}

    $matching = Get-Process | Where-Object { $_.MainWindowTitle -like "*$titleTag*" }
    foreach ($m in $matching) {
        try { Stop-Process -Id $m.Id -Force -ErrorAction SilentlyContinue } catch {}
    }

    $rec = [PSCustomObject]@{
        id = $sc.Id
        file_name = $sc.FileName
        file_path = $outPath
        sha256 = $capObj.sha256
        shell = $sc.Shell
        terminal_host = $sc.Host
        executable = $sc.Exe
        command = $sc.Command
        description = $sc.Description
        capture_status = $capObj.status
        hwnd = $capObj.hwnd
        window_title = $capObj.title
        window_rect = $capObj.rect
        timestamp_utc = (Get-Date).ToUniversalTime().ToString('o')
        file_size_bytes = (Get-Item $outPath).Length
    }
    $results += $rec
    Write-Host "  -> Captured: $($sc.FileName) ($($rec.file_size_bytes) bytes, sha256: $($rec.sha256.Substring(0,12))...)" -ForegroundColor Green
}

$manifest = @{
    schema_version = 1
    total_screenshots = $results.Count
    generated_utc = (Get-Date).ToUniversalTime().ToString('o')
    capturing_tool = "NativeTerminalCapture (.NET System.Drawing.Graphics::CopyFromScreen + Win32 OpenInputDesktop/EnumWindows/GetWindowRect)"
    sandbox_root = $SandboxDir
    candidate_cli = $ulvoBin
    candidate_sha256 = "310153fc86a31a8bc5d997b37bb9ff34c56ed0da9e1bb8dfdbebf18f4636a4e4"
    screenshots = $results
}

$manifest | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath $ManifestPath -Encoding utf8
Write-Host "`nScreenshot manifest written to: $ManifestPath" -ForegroundColor Green
