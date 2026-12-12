param(
    [string]$Ico = (Join-Path $PSScriptRoot '..\assets\icon.ico'),
    [string]$Exe = (Join-Path $PSScriptRoot '..\target\debug\scplayer.exe')
)
$ErrorActionPreference = 'Stop'
$Ico = (Resolve-Path $Ico).Path
$Exe = (Resolve-Path $Exe).Path
Write-Output "ico: $Ico"
Write-Output "exe: $Exe"

Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;

public static class WinRes {
    [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    public static extern IntPtr BeginUpdateResourceW(string fileName, bool deleteExisting);

    [DllImport("kernel32.dll", SetLastError = true)]
    public static extern bool UpdateResourceW(IntPtr hUpdate, IntPtr lpType, IntPtr lpName, ushort wLanguage, byte[] lpData, uint cbData);

    [DllImport("kernel32.dll", SetLastError = true)]
    public static extern bool EndUpdateResourceW(IntPtr hUpdate, bool discard);
}
'@

$bytes = [System.IO.File]::ReadAllBytes($Ico)
$reserved = [BitConverter]::ToUInt16($bytes, 0)
$type     = [BitConverter]::ToUInt16($bytes, 2)
$count    = [BitConverter]::ToUInt16($bytes, 4)
if ($reserved -ne 0 -or $type -ne 1 -or $count -lt 1 -or $count -gt 32) {
    throw "not a valid .ico (reserved=$reserved type=$type count=$count)"
}
Write-Output "entries: $count"

$entries = @()
for ($i = 0; $i -lt $count; $i++) {
    $o = 6 + 16 * $i
    $entries += [pscustomobject]@{
        Width      = $bytes[$o]
        Height     = $bytes[$o + 1]
        ColorCount = $bytes[$o + 2]
        Reserved   = $bytes[$o + 3]
        Planes     = [BitConverter]::ToUInt16($bytes, $o + 4)
        BitCount   = [BitConverter]::ToUInt16($bytes, $o + 6)
        Size       = [BitConverter]::ToUInt32($bytes, $o + 8)
        Offset     = [BitConverter]::ToUInt32($bytes, $o + 12)
        Id         = $i + 1
    }
}

$grp = New-Object System.IO.MemoryStream
$bw = New-Object System.IO.BinaryWriter($grp)
$bw.Write([UInt16]0)
$bw.Write([UInt16]1)
$bw.Write([UInt16]$count)
foreach ($e in $entries) {
    $bw.Write([Byte]$e.Width)
    $bw.Write([Byte]$e.Height)
    $bw.Write([Byte]$e.ColorCount)
    $bw.Write([Byte]$e.Reserved)
    $bw.Write([UInt16]$e.Planes)
    $bw.Write([UInt16]$e.BitCount)
    $bw.Write([UInt32]$e.Size)
    $bw.Write([UInt16]$e.Id)
}
$bw.Flush()
$grpBytes = $grp.ToArray()
$bw.Dispose(); $grp.Dispose()

$RT_ICON = [IntPtr]3
$RT_GROUP_ICON = [IntPtr]14
$LANG = [UInt16]0

$h = [WinRes]::BeginUpdateResourceW($Exe, $false)
if ($h -eq [IntPtr]::Zero) {
    throw ("BeginUpdateResource failed: " + [Runtime.InteropServices.Marshal]::GetLastWin32Error())
}
$ok = $true
foreach ($e in $entries) {
    $blob = New-Object byte[] $e.Size
    [Array]::Copy($bytes, [int]$e.Offset, $blob, 0, [int]$e.Size)
    $r = [WinRes]::UpdateResourceW($h, $RT_ICON, [IntPtr]$e.Id, $LANG, $blob, [uint32]$blob.Length)
    if (-not $r) {
        $err = [Runtime.InteropServices.Marshal]::GetLastWin32Error()
        Write-Output ("UpdateResource RT_ICON id=" + $e.Id + " failed err=" + $err)
        $ok = $false; break
    }
    Write-Output ("icon id=" + $e.Id + " size=" + $e.Size + " ok")
}
if ($ok) {
    $r = [WinRes]::UpdateResourceW($h, $RT_GROUP_ICON, [IntPtr]1, $LANG, $grpBytes, [uint32]$grpBytes.Length)
    if (-not $r) {
        $err = [Runtime.InteropServices.Marshal]::GetLastWin32Error()
        Write-Output ("UpdateResource RT_GROUP_ICON failed err=" + $err)
        $ok = $false
    } else {
        Write-Output "group icon ok"
    }
}
$end = [WinRes]::EndUpdateResourceW($h, (-not $ok))
if (-not $end) {
    $err = [Runtime.InteropServices.Marshal]::GetLastWin32Error()
    throw ("EndUpdateResource failed err=" + $err)
}
if (-not $ok) { throw "icon embedding aborted" }
Write-Output "embedded $count icons into $Exe"
