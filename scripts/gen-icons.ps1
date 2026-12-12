param()
Add-Type -AssemblyName System.Drawing
$ErrorActionPreference = 'Stop'

$assets = Join-Path $PSScriptRoot '..\assets'
$fontPath = Join-Path $assets 'fonts\Onest-Regular.ttf'
$pfc = New-Object System.Drawing.Text.PrivateFontCollection
$pfc.AddFontFile($fontPath)
$family = $pfc.Families[0]

$blue = [System.Drawing.Color]::FromArgb(255, 0, 126, 255)
$ink = [System.Drawing.Color]::FromArgb(255, 20, 21, 25)
$border = [System.Drawing.Color]::FromArgb(255, 227, 228, 235)
$top = [System.Drawing.Color]::FromArgb(255, 253, 253, 254)
$bottom = [System.Drawing.Color]::FromArgb(255, 247, 247, 250)

# The artwork is drawn at 4x and downsampled once, so every size keeps clean
# antialiased edges instead of inheriting blur from a small source bitmap.
function New-Card([int]$size) {
    $ss = 4
    $big = $size * $ss
    $bmp = New-Object System.Drawing.Bitmap $big, $big, ([System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
    $g.CompositingQuality = [System.Drawing.Drawing2D.CompositingQuality]::HighQuality
    $g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
    $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
    $g.TextRenderingHint = [System.Drawing.Text.TextRenderingHint]::AntiAliasGridFit
    $g.Clear([System.Drawing.Color]::Transparent)

    $r = [single]($big * 0.265)
    $d = 2 * $r
    $path = New-Object System.Drawing.Drawing2D.GraphicsPath
    $path.AddArc(0, 0, $d, $d, 180, 90)
    $path.AddArc($big - $d, 0, $d, $d, 270, 90)
    $path.AddArc($big - $d, $big - $d, $d, $d, 0, 90)
    $path.AddArc(0, $big - $d, $d, $d, 90, 90)
    $path.CloseFigure()

    $rect = New-Object System.Drawing.Rectangle 0, 0, $big, $big
    $fill = New-Object System.Drawing.Drawing2D.LinearGradientBrush $rect, $top, $bottom, 90.0
    $g.FillPath($fill, $path)

    $clip = $g.Save()
    $g.SetClip($path)

    # Wordmark geometry matches the original card: "ex" occupies 476x220 and
    # the slash runs from (672,676) to (800,352) on a 1024px canvas.
    $k = $big / 1024.0
    $gp = New-Object System.Drawing.Drawing2D.GraphicsPath
    $sf = [System.Drawing.StringFormat]::GenericTypographic
    $gp.AddString('ex', $family, 0, 1000.0, (New-Object System.Drawing.PointF 0, 0), $sf)
    $b = $gp.GetBounds()
    $m = New-Object System.Drawing.Drawing2D.Matrix
    $m.Scale([single](476.0 * $k / $b.Width), [single](220.0 * $k / $b.Height))
    $gp.Transform($m)
    $b2 = $gp.GetBounds()
    $m2 = New-Object System.Drawing.Drawing2D.Matrix
    $m2.Translate([single](160 * $k - $b2.X), [single](416 * $k - $b2.Y))
    $gp.Transform($m2)

    $blueBrush = New-Object System.Drawing.SolidBrush $blue
    $g.FillPath($blueBrush, $gp)
    $thick = New-Object System.Drawing.Pen $blueBrush, ([single](9.0 * $k))
    $thick.LineJoin = [System.Drawing.Drawing2D.LineJoin]::Round
    $g.DrawPath($thick, $gp)

    $slashPen = New-Object System.Drawing.Pen $ink, ([single](64.0 * $k))
    $slashPen.StartCap = [System.Drawing.Drawing2D.LineCap]::Flat
    $slashPen.EndCap = [System.Drawing.Drawing2D.LineCap]::Flat
    $g.DrawLine(
        $slashPen,
        (New-Object System.Drawing.PointF ([single](672 * $k)), ([single](676 * $k))),
        (New-Object System.Drawing.PointF ([single](800 * $k)), ([single](352 * $k)))
    )

    $g.Restore($clip)

    $borderWidth = [single]([Math]::Max(1.0, $big * 0.0055))
    $borderPen = New-Object System.Drawing.Pen $border, $borderWidth
    $borderPen.Alignment = [System.Drawing.Drawing2D.PenAlignment]::Inset
    $g.DrawPath($borderPen, $path)

    $fill.Dispose(); $blueBrush.Dispose(); $thick.Dispose(); $slashPen.Dispose()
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
