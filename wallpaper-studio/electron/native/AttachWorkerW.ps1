param(
  [Parameter(Mandatory = $true)]
  [ValidateSet('attach', 'detach', 'checkFullscreen')]
  [string]$Action,

  [long]$Hwnd = 0
)

$ErrorActionPreference = 'Stop'

$code = @"
using System;
using System.Runtime.InteropServices;
using System.Text;

public static class WinWallpaperHost {
  public delegate bool EnumWindowsProc(IntPtr hWnd, IntPtr lParam);

  [DllImport("user32.dll", CharSet = CharSet.Unicode)]
  public static extern IntPtr FindWindow(string lpClassName, string lpWindowName);

  [DllImport("user32.dll", CharSet = CharSet.Unicode)]
  public static extern IntPtr FindWindowEx(IntPtr parent, IntPtr childAfter, string className, string windowName);

  [DllImport("user32.dll")]
  public static extern bool EnumWindows(EnumWindowsProc lpEnumFunc, IntPtr lParam);

  [DllImport("user32.dll")]
  public static extern IntPtr SendMessageTimeout(IntPtr hWnd, uint Msg, IntPtr wParam, IntPtr lParam, uint fuFlags, uint uTimeout, out IntPtr lpdwResult);

  [DllImport("user32.dll")]
  public static extern IntPtr SetParent(IntPtr hWndChild, IntPtr hWndNewParent);

  [DllImport("user32.dll")]
  public static extern IntPtr GetParent(IntPtr hWnd);

  [DllImport("user32.dll")]
  public static extern int GetWindowLong(IntPtr hWnd, int nIndex);

  [DllImport("user32.dll")]
  public static extern int SetWindowLong(IntPtr hWnd, int nIndex, int dwNewLong);

  [DllImport("user32.dll")]
  public static extern bool SetWindowPos(IntPtr hWnd, IntPtr hWndInsertAfter, int X, int Y, int cx, int cy, uint uFlags);

  [DllImport("user32.dll")]
  public static extern int GetSystemMetrics(int nIndex);

  [DllImport("user32.dll")]
  public static extern IntPtr GetForegroundWindow();

  [DllImport("user32.dll")]
  public static extern bool IsZoomed(IntPtr hWnd);

  [DllImport("user32.dll")]
  public static extern bool GetWindowRect(IntPtr hWnd, out RECT lpRect);

  [DllImport("user32.dll", CharSet = CharSet.Unicode)]
  public static extern int GetClassName(IntPtr hWnd, StringBuilder lpClassName, int nMaxCount);

  [StructLayout(LayoutKind.Sequential)]
  public struct RECT {
    public int Left;
    public int Top;
    public int Right;
    public int Bottom;
  }

  public const int GWL_EXSTYLE = -20;
  public const int WS_EX_TOOLWINDOW = 0x00000080;
  public const int WS_EX_NOACTIVATE = 0x08000000;
  public const int WS_EX_LAYERED = 0x00080000;
  public const uint SWP_NOACTIVATE = 0x0010;
  public const uint SWP_SHOWWINDOW = 0x0040;
  public const uint SMTO_NORMAL = 0x0000;
  public static readonly IntPtr HWND_TOP = IntPtr.Zero;
  public static readonly IntPtr HWND_BOTTOM = new IntPtr(1);

  public static IntPtr FindWorkerW() {
    IntPtr found = IntPtr.Zero;
    EnumWindows((top, lparam) => {
      IntPtr defView = FindWindowEx(top, IntPtr.Zero, "SHELLDLL_DefView", null);
      if (defView != IntPtr.Zero) {
        IntPtr worker = FindWindowEx(IntPtr.Zero, top, "WorkerW", null);
        if (worker != IntPtr.Zero) {
          found = worker;
          return false;
        }
      }
      return true;
    }, IntPtr.Zero);
    return found;
  }

  public static bool IsFullscreenForeground() {
    IntPtr fg = GetForegroundWindow();
    if (fg == IntPtr.Zero) return false;
    StringBuilder sb = new StringBuilder(64);
    GetClassName(fg, sb, sb.Capacity);
    string cls = sb.ToString();
    if (cls == "Progman" || cls == "WorkerW" || cls == "Shell_TrayWnd") return false;
    if (IsZoomed(fg)) return true;
    RECT r;
    if (!GetWindowRect(fg, out r)) return false;
    int sw = GetSystemMetrics(0);
    int sh = GetSystemMetrics(1);
    return (r.Right - r.Left) >= (sw - 8) && (r.Bottom - r.Top) >= (sh - 48);
  }
}
"@

Add-Type -TypeDefinition $code -Language CSharp

if ($Action -eq 'checkFullscreen') {
  $isFs = [WinWallpaperHost]::IsFullscreenForeground()
  @{ fullscreen = $isFs } | ConvertTo-Json -Compress
  exit 0
}

$target = [IntPtr]::new($Hwnd)

if ($Action -eq 'detach') {
  [WinWallpaperHost]::SetParent($target, [IntPtr]::Zero) | Out-Null
  @{ attached = $false; mode = 'none'; message = 'Detached from desktop host.' } | ConvertTo-Json -Compress
  exit 0
}

try {
  $vx = [WinWallpaperHost]::GetSystemMetrics(76) # SM_XVIRTUALSCREEN
  $vy = [WinWallpaperHost]::GetSystemMetrics(77) # SM_YVIRTUALSCREEN
  $vw = [Math]::Max([WinWallpaperHost]::GetSystemMetrics(78), [WinWallpaperHost]::GetSystemMetrics(0))
  $vh = [Math]::Max([WinWallpaperHost]::GetSystemMetrics(79), [WinWallpaperHost]::GetSystemMetrics(1))

  $ex = [WinWallpaperHost]::GetWindowLong($target, [WinWallpaperHost]::GWL_EXSTYLE)
  $ex = $ex -bor [WinWallpaperHost]::WS_EX_TOOLWINDOW -bor [WinWallpaperHost]::WS_EX_NOACTIVATE
  [WinWallpaperHost]::SetWindowLong($target, [WinWallpaperHost]::GWL_EXSTYLE, $ex) | Out-Null

  $progman = [WinWallpaperHost]::FindWindow('Progman', $null)
  if ($progman -eq [IntPtr]::Zero) {
    [WinWallpaperHost]::SetWindowPos($target, [WinWallpaperHost]::HWND_BOTTOM, $vx, $vy, $vw, $vh, [WinWallpaperHost]::SWP_NOACTIVATE -bor [WinWallpaperHost]::SWP_SHOWWINDOW) | Out-Null
    @{ attached = $false; mode = 'fallback-desktop'; message = 'Progman window not found; using bottom-most fallback window.' } | ConvertTo-Json -Compress
    exit 0
  }

  $res = [IntPtr]::Zero
  [WinWallpaperHost]::SendMessageTimeout($progman, 0x052C, [IntPtr]::new(0x0D), [IntPtr]::new(1), [WinWallpaperHost]::SMTO_NORMAL, 1000, [ref]$res) | Out-Null

  # Path A: Windows 11 24H2+ Raised Desktop (SHELLDLL_DefView is direct child of Progman)
  $defView = [WinWallpaperHost]::FindWindowEx($progman, [IntPtr]::Zero, 'SHELLDLL_DefView', $null)
  if ($defView -ne [IntPtr]::Zero) {
    [WinWallpaperHost]::SetParent($target, $progman) | Out-Null
    $actual = [WinWallpaperHost]::GetParent($target)
    if ($actual -eq $progman) {
      [WinWallpaperHost]::SetWindowPos($target, $defView, 0, 0, $vw, $vh, [WinWallpaperHost]::SWP_NOACTIVATE -bor [WinWallpaperHost]::SWP_SHOWWINDOW) | Out-Null
      @{ attached = $true; mode = 'native-workerw'; workerW = $progman.ToString(); message = 'Attached behind desktop icons (Windows 11 24H2+ Raised Progman).' } | ConvertTo-Json -Compress
      exit 0
    }
  }

  # Path B: Windows 10 & Windows 11 22H2/23H2 (WorkerW sibling behind SHELLDLL_DefView)
  $worker = [WinWallpaperHost]::FindWorkerW()
  if ($worker -ne [IntPtr]::Zero) {
    [WinWallpaperHost]::SetParent($target, $worker) | Out-Null
    $actual = [WinWallpaperHost]::GetParent($target)
    if ($actual -eq $worker) {
      [WinWallpaperHost]::SetWindowPos($target, [WinWallpaperHost]::HWND_TOP, 0, 0, $vw, $vh, [WinWallpaperHost]::SWP_NOACTIVATE -bor [WinWallpaperHost]::SWP_SHOWWINDOW) | Out-Null
      @{ attached = $true; mode = 'native-workerw'; workerW = $worker.ToString(); message = 'Attached behind desktop icons via native WorkerW sibling.' } | ConvertTo-Json -Compress
      exit 0
    }
  }

  [WinWallpaperHost]::SetWindowPos($target, [WinWallpaperHost]::HWND_BOTTOM, $vx, $vy, $vw, $vh, [WinWallpaperHost]::SWP_NOACTIVATE -bor [WinWallpaperHost]::SWP_SHOWWINDOW) | Out-Null
  @{ attached = $false; mode = 'fallback-desktop'; message = 'WorkerW attachment was rejected by Windows; running in bottom-most fallback mode.' } | ConvertTo-Json -Compress
} catch {
  @{ attached = $false; mode = 'fallback-desktop'; message = "Native attachment failed: $($_.Exception.Message)" } | ConvertTo-Json -Compress
}
