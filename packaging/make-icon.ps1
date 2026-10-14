<#
Draws the LightTM icon (rounded blue tile with a white activity graph) at all
standard sizes and packs them into assets\lighttm.ico (PNG-compressed entries).
Also writes assets\lighttm-256.png as a preview.
#>
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
$assets = Join-Path (Split-Path $PSScriptRoot -Parent) 'assets'
New-Item -ItemType Directory -Force -Path $assets | Out-Null

function New-RoundedRect([float]$x, [float]$y, [float]$w, [float]$h, [float]$r) {
    $p = New-Object System.Drawing.Drawing2D.GraphicsPath
    $d = 2 * $r
    $p.AddArc($x, $y, $d, $d, 180, 90)
    $p.AddArc($x + $w - $d, $y, $d, $d, 270, 90)
    $p.AddArc($x + $w - $d, $y + $h - $d, $d, $d, 0, 90)
    $p.AddArc($x, $y + $h - $d, $d, $d, 90, 90)
    $p.CloseFigure()
    $p
}

function New-IconBitmap([int]$s) {
    $bmp = New-Object System.Drawing.Bitmap $s, $s, ([System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = 'AntiAlias'
    $g.PixelOffsetMode = 'HighQuality'
    $g.Clear([System.Drawing.Color]::Transparent)

    $m = [Math]::Max(0.5, $s * 0.04)            # outer margin
    $tile = New-RoundedRect $m $m ($s - 2 * $m) ($s - 2 * $m) ($s * 0.22)
    $top = [System.Drawing.Color]::FromArgb(255, 56, 152, 236)
    $bottom = [System.Drawing.Color]::FromArgb(255, 16, 82, 170)
    $grad = New-Object System.Drawing.Drawing2D.LinearGradientBrush ([System.Drawing.PointF]::new(0, 0)), ([System.Drawing.PointF]::new(0, $s)), $top, $bottom
    $g.FillPath($grad, $tile)

    # Activity graph: fewer points at small sizes so it stays crisp.
    $shape = if ($s -le 24) { @(0.62, 0.62, 0.30, 0.70, 0.45) } else { @(0.66, 0.60, 0.64, 0.38, 0.72, 0.30, 0.52, 0.44) }
    $left = $s * 0.18; $right = $s * 0.82; $yTop = $s * 0.24; $yBot = $s * 0.78
    $pts = for ($i = 0; $i -lt $shape.Count; $i++) {
        [System.Drawing.PointF]::new($left + ($right - $left) * $i / ($shape.Count - 1), $yTop + ($yBot - $yTop) * $shape[$i])
    }
    if ($s -ge 32) {
        $area = New-Object System.Drawing.Drawing2D.GraphicsPath
        $area.AddLines($pts)
        $area.AddLine($pts[-1], [System.Drawing.PointF]::new($right, $yBot))
        $area.AddLine([System.Drawing.PointF]::new($right, $yBot), [System.Drawing.PointF]::new($left, $yBot))
        $area.CloseFigure()
        $fill = New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(70, 255, 255, 255))
        $g.FillPath($fill, $area)
        # Baseline
        $base = New-Object System.Drawing.Pen ([System.Drawing.Color]::FromArgb(140, 255, 255, 255)), ([Math]::Max(1, $s / 48))
        $g.DrawLine($base, $left, $yBot, $right, $yBot)
    }
    $width = if ($s -le 24) { [Math]::Max(1.6, $s * 0.09) } elseif ($s -le 64) { $s * 0.07 } else { $s * 0.05 }
    $pen = New-Object System.Drawing.Pen ([System.Drawing.Color]::White), $width
    $pen.LineJoin = 'Round'; $pen.StartCap = 'Round'; $pen.EndCap = 'Round'
    $g.DrawLines($pen, $pts)

    $g.Dispose()
    $bmp
}

$sizes = 16, 20, 24, 32, 40, 48, 64, 96, 128, 256
$images = foreach ($s in $sizes) {
    $bmp = New-IconBitmap $s
    $ms = New-Object System.IO.MemoryStream
    $bmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
    if ($s -eq 256) { $bmp.Save((Join-Path $assets "lighttm-256.png"), [System.Drawing.Imaging.ImageFormat]::Png) }
    $bmp.Dispose()
    , $ms.ToArray()
}

# ICO container: header, directory entries, then PNG payloads.
$out = New-Object System.IO.MemoryStream
$w = New-Object System.IO.BinaryWriter $out
$w.Write([UInt16]0); $w.Write([UInt16]1); $w.Write([UInt16]$sizes.Count)
$offset = 6 + 16 * $sizes.Count
for ($i = 0; $i -lt $sizes.Count; $i++) {
    $s = $sizes[$i]; $len = $images[$i].Length
    $w.Write([byte]($s % 256)); $w.Write([byte]($s % 256)); $w.Write([byte]0); $w.Write([byte]0)
    $w.Write([UInt16]1); $w.Write([UInt16]32); $w.Write([UInt32]$len); $w.Write([UInt32]$offset)
    $offset += $len
}
foreach ($img in $images) { $w.Write($img) }
$w.Flush()
[System.IO.File]::WriteAllBytes((Join-Path $assets 'lighttm.ico'), $out.ToArray())
Write-Host "Icon written to $(Join-Path $assets 'lighttm.ico')"
