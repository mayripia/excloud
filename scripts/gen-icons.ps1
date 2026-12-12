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
$border = [System.Drawing.Color]::FromArgb(255, 224, 225, 232)
$top = [System.Drawing.Color]::FromArgb(255, 254, 254, 255)
$bottom = [System.Drawing.Color]::FromArgb(255, 246, 246, 249)

# Squircle: superellipse sampled every degree so the curvature runs smoothly
# along the edges instead of breaking where circular arcs meet the straight
# sides. Exponent 3.6 reads as a generous, even rounding.
function New-SquirclePath([single]$w, [single]$h, [double]$n) {
    $segments = 720
    $pts = New-Object 'System.Drawing.PointF[]' $segments
    $cx = $w / 2.0
    $cy = $h / 2.0
    for ($i = 0; $i -lt $segments; $i++) {
        $t = 2.0 * [Math]::PI * $i / $segments
        $c = [Math]::Cos($t)
        $s = [Math]::Sin($t)
        $x = $cx + $cx * [Math]::Sign($c) * [Math]::Pow([Math]::Abs($c), 2.0 / $n)
        $y = $cy + $cy * [Math]::Sign($s) * [Math]::Pow([Math]::Abs($s), 2.0 / $n)
        $pts[$i] = New-Object System.Drawing.PointF ([single]$x), ([single]$y)
    }
    $path = New-Object System.Drawing.Drawing2D.GraphicsPath
    $path.AddPolygon($pts)
    return $path
}

function New-Card([int]$size) {
    # Render 16x oversized for small icons and 10x for mid sizes; the single
    # high-quality downsample keeps strokes crisp at every size.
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

    $inset = [single]($big * 0.012)
    $path = New-SquirclePath ([single]($big - 2 * $inset)) ([single]($big - 2 * $inset)) 3.6
    $m0 = New-Object System.Drawing.Drawing2D.Matrix
    $m0.Translate($inset, $inset)
    $path.Transform($m0)

    $rect = New-Object System.Drawing.Rectangle 0, 0, $big, $big
    $fill = New-Object System.Drawing.Drawing2D.LinearGradientBrush $rect, $top, $bottom, 90.0
    $g.FillPath($fill, $path)

    $clip = $g.Save()
    $g.SetClip($path)

    # Wordmark: "ex" left-aligned in the upper-left half, slash rising to the
    # top-right. Bounds are scaled uniformly so the letterforms keep shape.
    # At 24 px and below the slash turns into a smudge, so the mark switches
    # to a larger centered wordmark without it.
    $tiny = $size -le 24
    if ($tiny) {
        $boxW = 760.0; $boxH = 360.0; $left = $big / 2.0 - 380.0 * $k
        $centerY = $big / 2.0; $strokeW = 30.0
    } else {
        $boxW = 580.0; $boxH = 270.0; $left = 120.0 * $k
        $centerY = 520.0 * $k; $strokeW = 21.0
    }

    $gp = New-Object System.Drawing.Drawing2D.GraphicsPath
    $sf = [System.Drawing.StringFormat]::GenericTypographic
    $gp.AddString('ex', $family, 0, 1000.0, (New-Object System.Drawing.PointF 0, 0), $sf)
    $b = $gp.GetBounds()
    $scale = [Math]::Min($boxW * $k / $b.Width, $boxH * $k / $b.Height)
    $scale = [single]$scale
    $m = New-Object System.Drawing.Drawing2D.Matrix
    $m.Scale($scale, $scale)
    $gp.Transform($m)
    $b2 = $gp.GetBounds()
    $m2 = New-Object System.Drawing.Drawing2D.Matrix
    $m2.Translate([single]($left - $b2.X), [single]($centerY - $b2.Y - $b2.Height / 2))
    $gp.Transform($m2)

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

    $borderWidth = [single]([Math]::Max(1.0, $big * 0.0045))
    $borderPen = New-Object System.Drawing.Pen $border, $borderWidth
    $borderPen.Alignment = [System.Drawing.Drawing2D.PenAlignment]::Inset
    $g.DrawPath($borderPen, $path)

    $fill.Dispose(); $blueBrush.Dispose(); $thick.Dispose()
    $borderPen.Dispose(); $path.Dispose(); $gp.Dispose(); $g.Dispose()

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
