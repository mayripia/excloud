param(
    [string]$Source = (Join-Path $PSScriptRoot '..\assets\icon-source.png')
)
Add-Type -AssemblyName System.Drawing
$ErrorActionPreference = 'Stop'

$assets = Join-Path $PSScriptRoot '..\assets'
$bytes = [System.IO.File]::ReadAllBytes($Source)
$src = [System.Drawing.Bitmap]::FromStream((New-Object System.IO.MemoryStream ($bytes, $false)))
$srcW = $src.Width
$srcH = $src.Height
Write-Output "source ${srcW}x${srcH}"

# Artwork proportions inside the source card (plain white there).
$cropX = [int]($srcW * 0.1465)
$cropY = [int]($srcH * 0.2832)
$cropW = [int]($srcW * 0.7275)
$cropH = [int]($srcH * 0.4199)

function New-Card([int]$size) {
    $bmp = New-Object System.Drawing.Bitmap $size, $size, ([System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
    $g.CompositingQuality = [System.Drawing.Drawing2D.CompositingQuality]::HighQuality
    $g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
    $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
    $g.Clear([System.Drawing.Color]::Transparent)

    $inset = [single]($size * 0.004)
    $rect = New-Object System.Drawing.RectangleF $inset, $inset, ([single]($size - 2 * $inset)), ([single]($size - 2 * $inset))
    $r = [single]($size * 0.225)
    $d = 2 * $r
    $path = New-Object System.Drawing.Drawing2D.GraphicsPath
    $path.AddArc($rect.X, $rect.Y, $d, $d, 180, 90)
    $path.AddArc($rect.Right - $d, $rect.Y, $d, $d, 270, 90)
    $path.AddArc($rect.Right - $d, $rect.Bottom - $d, $d, $d, 0, 90)
    $path.AddArc($rect.X, $rect.Bottom - $d, $d, $d, 90, 90)
    $path.CloseFigure()

    $bg = $src.GetPixel([int]($cropX + $cropW / 2), $cropY + 6)
    $fill = New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(255, $bg.R, $bg.G, $bg.B))
    $g.FillPath($fill, $path)

    $clipState = $g.Save()
    $g.SetClip($path)

    $k = $size / [double]$srcW
    $dest = New-Object System.Drawing.RectangleF ([single]($cropX * $k)), ([single]($cropY * $k)), ([single]($cropW * $k)), ([single]($cropH * $k))
    $srcRect = New-Object System.Drawing.Rectangle $cropX, $cropY, $cropW, $cropH
    $g.DrawImage($src, $dest, $srcRect, [System.Drawing.GraphicsUnit]::Pixel)

    $g.Restore($clipState)

    $borderWidth = [single]([Math]::Max(1.0, $size * 0.006))
    $borderPen = New-Object System.Drawing.Pen ([System.Drawing.Color]::FromArgb(255, 227, 228, 235)), $borderWidth
    $borderPen.Alignment = [System.Drawing.Drawing2D.PenAlignment]::Inset
    $g.DrawPath($borderPen, $path)

    $fill.Dispose(); $borderPen.Dispose(); $path.Dispose(); $g.Dispose()
    return $bmp
}

foreach ($size in 1024, 256, 32) {
    $bmp = New-Card $size
    $out = Join-Path $assets ("icon-$size.png")
    $bmp.Save($out, [System.Drawing.Imaging.ImageFormat]::Png)
    $bmp.Dispose()
    Write-Output "wrote $out"
}

$sizes = 256, 128, 64, 48, 32, 24, 16
$images = @()
foreach ($size in $sizes) {
    $bmp = New-Card $size
    $ms = New-Object System.IO.MemoryStream
    $bmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
    $images += , @{ Size = $size; Data = $ms.ToArray() }
    $ms.Dispose(); $bmp.Dispose()
}

$icoPath = Join-Path $assets 'icon.ico'
$fs = [System.IO.File]::Create($icoPath)
$bw = New-Object System.IO.BinaryWriter $fs
$bw.Write([UInt16]0)
$bw.Write([UInt16]1)
$bw.Write([UInt16]$images.Count)
$offset = 6 + 16 * $images.Count
foreach ($img in $images) {
    $dim = if ($img.Size -ge 256) { 0 } else { $img.Size }
    $bw.Write([Byte]$dim)
    $bw.Write([Byte]$dim)
    $bw.Write([Byte]0)
    $bw.Write([Byte]0)
    $bw.Write([UInt16]1)
    $bw.Write([UInt16]32)
    $bw.Write([UInt32]$img.Data.Length)
    $bw.Write([UInt32]$offset)
    $offset += $img.Data.Length
}
foreach ($img in $images) { $bw.Write($img.Data) }
$bw.Flush()
$bw.Dispose(); $fs.Dispose()
Write-Output "wrote $icoPath"

# Keep the recovered artwork around for future regeneration.
$keep = Join-Path $assets 'icon-source.png'
if ((Resolve-Path $Source).Path -ne $keep) {
    Copy-Item $Source $keep -Force
}
$src.Dispose()
