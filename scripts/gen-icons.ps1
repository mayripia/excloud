param()
Add-Type -AssemblyName System.Drawing
$ErrorActionPreference = 'Stop'

$assets = Join-Path $PSScriptRoot '..\assets'
$fontPath = Join-Path $assets 'fonts\Onest-Regular.ttf'
$pfc = New-Object System.Drawing.Text.PrivateFontCollection
$pfc.AddFontFile($fontPath)
$family = $pfc.Families[0]

$blue = [System.Drawing.Color]::FromArgb(255, 0, 126, 255)
$ink = [System.Drawing.Color]::FromArgb(255, 16, 17, 21)
$card = [System.Drawing.Color]::White

# Card geometry copied from the Antigravity icon: the white plate covers 82%
# of the canvas and its corners use 28.8% of the plate side, which is what
# gives the large, even rounding on all four corners. No border, flat white.
function New-CardPath([single]$big, [single]$marginFactor) {
    $margin = [single]($big * $marginFactor)
    $side = [single]($big - 2 * $margin)
    $r = [single]($side * 0.288)
    $d = [single]($r * 2)
    $path = New-Object System.Drawing.Drawing2D.GraphicsPath
    $path.AddArc($margin, $margin, $d, $d, 180, 90)
    $path.AddArc($margin + $side - $d, $margin, $d, $d, 270, 90)
    $path.AddArc($margin + $side - $d, $margin + $side - $d, $d, $d, 0, 90)
    $path.AddArc($margin, $margin + $side - $d, $d, $d, 90, 90)
    $path.CloseFigure()
    return $path
}

function New-Card([int]$size, [single]$margin = 0.0) {
    # Render oversized and downsample once; that keeps edges crisp at every
    # size without relying on the ICO reader's interpolation.
    $ss = if ($size -le 64) { 16 } elseif ($size -le 256) { 10 } else { 4 }
    $big = [int]($size * $ss)
    $k = $big / 1024.0

    $bmp = New-Object System.Drawing.Bitmap $big, $big, ([System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
    $g.CompositingQuality = [System.Drawing.Drawing2D.CompositingQuality]::HighQuality
    $g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
    $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
    $g.TextRenderingHint = [System.Drawing.Text.TextRenderingHint]::AntiAlias
    $g.Clear([System.Drawing.Color]::Transparent)

    # At taskbar sizes the standard 9% margin leaves the plate visibly smaller
    # than neighbouring app icons, so those entries (24/32/16) sit almost
    # edge-to-edge. Explorer-desktop sizes keep the airy reference margin.
    $marginFactor = if ($margin -gt 0) {
        $margin
    } elseif ($size -le 32) {
        0.015
    } else {
        0.09
    }
    $path = New-CardPath ([single]$big) ([single]$marginFactor)
    $fill = New-Object System.Drawing.SolidBrush $card
    $g.FillPath($fill, $path)

    $clip = $g.Save()
    $g.SetClip($path)

    # Wordmark: "ex" with the slash rising to the top-right. At 24 px and
    # below the slash smears, so the mark becomes a larger centered "ex".
    $tiny = $size -le 24
    if ($tiny) {
        $boxW = 680.0; $boxH = 330.0; $left = $big / 2.0 - 340.0 * $k
        $centerY = $big / 2.0; $strokeW = 28.0
    } else {
        $boxW = 580.0; $boxH = 270.0; $left = 120.0 * $k
        $centerY = 520.0 * $k; $strokeW = 21.0
    }

    $gp = New-Object System.Drawing.Drawing2D.GraphicsPath
    $sf = [System.Drawing.StringFormat]::GenericTypographic
    $gp.AddString('ex', $family, 0, 1000.0, (New-Object System.Drawing.PointF 0, 0), $sf)
    $b = $gp.GetBounds()
    $scale = [single]([Math]::Min($boxW * $k / $b.Width, $boxH * $k / $b.Height))
    $m = New-Object System.Drawing.Drawing2D.Matrix
    $m.Scale($scale, $scale)
    $gp.Transform($m)
    $b2 = $gp.GetBounds()
    $m2 = New-Object System.Drawing.Drawing2D.Matrix
    $m2.Translate([single]($left - $b2.X), [single]($centerY - $b2.Y - $b2.Height / 2))
    $gp.Transform($m2)

    if (-not $tiny) {
        # The mark is laid out big, then scaled to 0.65 of the v4 size around
        # its own centre, keeping exactly the position the v4 layout produced.
        # Pen widths scale with the matrix, so the stroke stays even.
        $placed = $gp.GetBounds()
        $half = 39.0 * $k
        $nx = 0.9324; $ny = 0.3616
        $slashLeft = 760.0 * $k - $half * $nx
        $slashRight = 912.0 * $k + $half * $nx
        $slashTop = 312.0 * $k - $half * $ny
        $slashBottom = 704.0 * $k + $half * $ny
        $markCx = ([Math]::Min($placed.X, $slashLeft) + [Math]::Max($placed.X + $placed.Width, $slashRight)) / 2.0
        $markCy = ([Math]::Min($placed.Y, $slashTop) + [Math]::Max($placed.Y + $placed.Height, $slashBottom)) / 2.0
        $cx = 0.9 * $markCx + 30.5 * $k
        $cy = 0.9 * $markCy + 42.8 * $k
        # Taskbar renditions keep the same plate but a larger wordmark, so
        # "ex/" stays readable next to other app icons; desktop sizes keep the
        # airy reference layout.
        $s = if ($size -le 32) { 0.92 } else { 0.65 }
        $wm = New-Object System.Drawing.Drawing2D.Matrix ([single]$s), ([single]0), ([single]0), ([single]$s), ([single]($cx - $s * $markCx)), ([single]($cy - $s * $markCy))
        $g.Transform = $wm
    }

    $blueBrush = New-Object System.Drawing.SolidBrush $blue
    $g.FillPath($blueBrush, $gp)
    $thick = New-Object System.Drawing.Pen $blueBrush, ([single]($strokeW * $k))
    $thick.LineJoin = [System.Drawing.Drawing2D.LineJoin]::Round
    $g.DrawPath($thick, $gp)

    if (-not $tiny) {
        $slashPen = New-Object System.Drawing.Pen $ink, ([single](78.0 * $k))
        $slashPen.StartCap = [System.Drawing.Drawing2D.LineCap]::Flat
        $slashPen.EndCap = [System.Drawing.Drawing2D.LineCap]::Flat
        $g.DrawLine(
            $slashPen,
            (New-Object System.Drawing.PointF ([single](760 * $k)), ([single](704 * $k))),
            (New-Object System.Drawing.PointF ([single](912 * $k)), ([single](312 * $k)))
        )
        $slashPen.Dispose()
    }

    $g.Restore($clip)
    $g.ResetTransform()

    $fill.Dispose(); $blueBrush.Dispose(); $thick.Dispose()
    $path.Dispose(); $gp.Dispose(); $g.Dispose()

    $out = New-Object System.Drawing.Bitmap $size, $size, ([System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $og = [System.Drawing.Graphics]::FromImage($out)
    $og.CompositingQuality = [System.Drawing.Drawing2D.CompositingQuality]::HighQuality
    $og.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
    $og.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
    $og.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::HighQuality
    $og.Clear([System.Drawing.Color]::Transparent)
    $attr = New-Object System.Drawing.Imaging.ImageAttributes
    $attr.SetWrapMode([System.Drawing.Drawing2D.WrapMode]::TileFlipXY)
    $dest = New-Object System.Drawing.Rectangle 0, 0, $size, $size
    $og.DrawImage($bmp, $dest, 0, 0, $big, $big, [System.Drawing.GraphicsUnit]::Pixel, $attr)
    $og.Dispose(); $bmp.Dispose(); $attr.Dispose()
    return $out
}

foreach ($size in 1024, 256, 32) {
    $bmp = New-Card $size
    $out = Join-Path $assets ("icon-$size.png")
    $bmp.Save($out, [System.Drawing.Imaging.ImageFormat]::Png)
    $bmp.Dispose()
    Write-Output "wrote $out"
}

# Window/taskbar icon: near edge-to-edge so the taskbar plate matches the
# visual size of neighbouring apps. The desktop shortcut keeps using the airy
# 9% plate above.
$bmp = New-Card 256 ([single]0.015)
$out = Join-Path $assets 'icon-taskbar.png'
$bmp.Save($out, [System.Drawing.Imaging.ImageFormat]::Png)
$bmp.Dispose()
Write-Output "wrote $out"

$sizes = 256, 128, 96, 64, 48, 32, 24, 16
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
