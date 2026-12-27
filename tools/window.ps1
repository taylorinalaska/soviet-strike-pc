# Drive the real window: tools/window.ps1 <out dir> "<seconds>:<key code hex>|shot|mem|<code>+ or - to hold and let go|size=WxH,..." [seconds in all]
# env GAME_ARGS: the game's arguments (PowerShell drops ones on its own command line that start with --).
# Keys go to the game's window only, and only that window is photographed.
param([string]$out, [string]$script, [int]$total = 20)
$arguments = if ($env:GAME_ARGS) { $env:GAME_ARGS } else { '--window' }
Add-Type -AssemblyName System.Drawing
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class Win {
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr w, uint m, IntPtr a, IntPtr b);
  [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr w, out R r);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern uint MapVirtualKey(uint k, uint t);
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr w, IntPtr a, int x, int y, int cx, int cy, uint f);
  [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr w, ref P p);
  public struct P { public int x, y; }
  public struct R { public int l, t, r, b; }
}
'@
[void][Win]::SetProcessDPIAware()
$root = Split-Path $PSScriptRoot
New-Item -ItemType Directory -Force $out | Out-Null
$p = Start-Process "$root\target\release\soviet-strike.exe" -ArgumentList $arguments -WorkingDirectory $root -PassThru -RedirectStandardError "$out\errors.txt"
$from = Get-Date
$n = 0
foreach ($step in $script -split ',') {
  $at, $what = $step -split ':'
  $wait = [double]$at - ((Get-Date) - $from).TotalSeconds
  if ($wait -gt 0) { Start-Sleep -Milliseconds ([int]($wait * 1000)) }
  $p.Refresh(); if ($p.HasExited) { "ended with $($p.ExitCode)"; break }
  $w = $p.MainWindowHandle
  if ($what -eq 'mem') { "$at s: $([int]($p.PrivateMemorySize64 / 1MB)) MB" }
  elseif ($what -eq 'shot') {
    $r = New-Object Win+R; [void][Win]::GetClientRect($w, [ref]$r)
    $b = New-Object System.Drawing.Bitmap $r.r, $r.b
    # What the screen really shows, with the window held in front of the others. (PrintWindow gives white for some graphics cards.)
    [void][Win]::SetWindowPos($w, [IntPtr](-1), 0, 0, 0, 0, 0x13); Start-Sleep -Milliseconds 150
    $c = New-Object Win+P; [void][Win]::ClientToScreen($w, [ref]$c)
    $g = [System.Drawing.Graphics]::FromImage($b); $g.CopyFromScreen($c.x, $c.y, 0, 0, $b.Size); $n++
    $b.Save("$out\w$('{0:d2}' -f $n).png"); $g.Dispose(); $b.Dispose()
  } elseif ($what -like 'size=*') { $x, $y = $what.Substring(5) -split 'x'; [void][Win]::SetWindowPos($w, 0, 0, 0, [int]$x, [int]$y, 6) }
  elseif ($what -match '^([0-9A-Fa-f]{2})([+-])$') {
    $k = [Convert]::ToUInt32($Matches[1], 16); $up = $Matches[2] -eq '-'
    $l = [int64][Win]::MapVirtualKey($k, 0) * 65536 + $(if ($k -ge 0x25 -and $k -le 0x28) { 0x1000000 } else { 0 }) + $(if ($up) { 0xC0000001 } else { 1 })
    [void][Win]::PostMessage($w, $(if ($up) { 0x101 } else { 0x100 }), [IntPtr][int]$k, [IntPtr]$l)
  }
  else {
    $k = [Convert]::ToUInt32($what, 16); $scan = [int64][Win]::MapVirtualKey($k, 0)
    $extra = if ($k -ge 0x25 -and $k -le 0x28) { 0x1000000 } else { 0 }
    [void][Win]::PostMessage($w, 0x100, [IntPtr][int]$k, [IntPtr]($scan * 65536 + $extra + 1)); Start-Sleep -Milliseconds 80
    [void][Win]::PostMessage($w, 0x101, [IntPtr][int]$k, [IntPtr]($scan * 65536 + $extra + 0xC0000001))
  }
}
$wait = $total - ((Get-Date) - $from).TotalSeconds
if ($wait -gt 0 -and -not $p.HasExited) { Start-Sleep -Milliseconds ([int]($wait * 1000)) }
if (-not $p.HasExited) { "running, $([int]($p.WorkingSet64 / 1MB)) MB, processor $([math]::Round($p.TotalProcessorTime.TotalSeconds / ((Get-Date) - $from).TotalSeconds * 100))% of one core"; [void]$p.CloseMainWindow(); if (-not $p.WaitForExit(5000)) { 'did not close'; $p.Kill() } else { "closed, $($p.ExitCode)" } }
