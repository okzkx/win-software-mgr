# 生成 WinAtlas（视界清册）暖纸墨蓝风格应用图标（32x32, 128x128, 256x256 PNG 与多尺寸 icon.ico）
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing

$iconsDir = Join-Path (Split-Path -Parent $PSScriptRoot) 'src-tauri\icons'
New-Item -ItemType Directory -Force -Path $iconsDir | Out-Null

function New-WinAtlasIconBitmap([int]$Size) {
  $bmp = New-Object System.Drawing.Bitmap($Size, $Size, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
  $g.Clear([System.Drawing.Color]::Transparent)

  $pad = [float]($Size * 0.06)
  $rectW = [float]($Size - 2 * $pad)
  $rad = [float]($Size * 0.22)

  $path = New-Object System.Drawing.Drawing2D.GraphicsPath
  $d = $rad * 2
  $path.AddArc($pad, $pad, $d, $d, 180, 90)
  $path.AddArc($pad + $rectW - $d, $pad, $d, $d, 270, 90)
  $path.AddArc($pad + $rectW - $d, $pad + $rectW - $d, $d, $d, 0, 90)
  $path.AddArc($pad, $pad + $rectW - $d, $d, $d, 90, 90)
  $path.CloseFigure()

  # 深墨蓝渐层底板
  $bgBrush = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
    (New-Object System.Drawing.PointF($pad, $pad)),
    (New-Object System.Drawing.PointF($Size, $Size)),
    ([System.Drawing.Color]::FromArgb(255, 27, 86, 142)),
    ([System.Drawing.Color]::FromArgb(255, 17, 54, 92))
  )
  $g.FillPath($bgBrush, $path)

  # 暖纸细描边
  $borderPen = New-Object System.Drawing.Pen(([System.Drawing.Color]::FromArgb(225, 248, 244, 216)), [Math]::Max(1.0, $Size * 0.03))
  $g.DrawPath($borderPen, $path)

  # 磁盘归属三色分段环（翠绿应用 + 暖琥珀非应用 + 象牙白主圆环）
  $ringMargin = [float]($Size * 0.23)
  $ringW = [float]($Size - 2 * $ringMargin)
  $strokeW = [float][Math]::Max(2.2, $Size * 0.115)

  $penIvory = New-Object System.Drawing.Pen(([System.Drawing.Color]::FromArgb(250, 252, 252, 243)), $strokeW)
  $penEmerald = New-Object System.Drawing.Pen(([System.Drawing.Color]::FromArgb(255, 52, 211, 153)), $strokeW)
  $penAmber = New-Object System.Drawing.Pen(([System.Drawing.Color]::FromArgb(255, 245, 184, 65)), $strokeW)
  $penIvory.StartCap = [System.Drawing.Drawing2D.LineCap]::Round
  $penIvory.EndCap = [System.Drawing.Drawing2D.LineCap]::Round
  $penEmerald.StartCap = [System.Drawing.Drawing2D.LineCap]::Round
  $penEmerald.EndCap = [System.Drawing.Drawing2D.LineCap]::Round
  $penAmber.StartCap = [System.Drawing.Drawing2D.LineCap]::Round
  $penAmber.EndCap = [System.Drawing.Drawing2D.LineCap]::Round

  $g.DrawArc($penIvory, $ringMargin, $ringMargin, $ringW, $ringW, -90, 175)
  $g.DrawArc($penEmerald, $ringMargin, $ringMargin, $ringW, $ringW, 102, 95)
  $g.DrawArc($penAmber, $ringMargin, $ringMargin, $ringW, $ringW, 214, 42)

  # 中心象牙白圆点（象征全盘守恒锚点）
  $dotR = [float]($Size * 0.085)
  $cx = [float]($Size * 0.5 - $dotR)
  $cy = [float]($Size * 0.5 - $dotR)
  $dotBrush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(250, 252, 252, 243))
  $g.FillEllipse($dotBrush, $cx, $cy, $dotR * 2, $dotR * 2)

  $dotBrush.Dispose()
  $penAmber.Dispose(); $penEmerald.Dispose(); $penIvory.Dispose()
  $borderPen.Dispose(); $bgBrush.Dispose(); $path.Dispose(); $g.Dispose()
  return $bmp
}

$sizes = @(
  @{ Name = '32x32.png'; Size = 32 },
  @{ Name = '128x128.png'; Size = 128 },
  @{ Name = '128x128@2x.png'; Size = 256 }
)

$pngBytesList = @()
foreach ($item in $sizes) {
  $bmp = New-WinAtlasIconBitmap -Size $item.Size
  $outPath = Join-Path $iconsDir $item.Name
  $bmp.Save($outPath, [System.Drawing.Imaging.ImageFormat]::Png)
  $ms = New-Object System.IO.MemoryStream
  $bmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
  $pngBytesList += @{ Size = $item.Size; Bytes = $ms.ToArray() }
  $ms.Dispose()
  $bmp.Dispose()
}

$icoPath = Join-Path $iconsDir 'icon.ico'
$fs = [System.IO.File]::Create($icoPath)
$bw = New-Object System.IO.BinaryWriter($fs)
try {
  $count = $pngBytesList.Count
  $bw.Write([uint16]0)
  $bw.Write([uint16]1)
  $bw.Write([uint16]$count)
  $offset = 6 + 16 * $count
  foreach ($entry in $pngBytesList) {
    $dim = if ($entry.Size -ge 256) { [byte]0 } else { [byte]$entry.Size }
    $bw.Write($dim)
    $bw.Write($dim)
    $bw.Write([byte]0)
    $bw.Write([byte]0)
    $bw.Write([uint16]1)
    $bw.Write([uint16]32)
    $bw.Write([uint32]$entry.Bytes.Length)
    $bw.Write([uint32]$offset)
    $offset += $entry.Bytes.Length
  }
  foreach ($entry in $pngBytesList) {
    $bw.Write($entry.Bytes)
  }
} finally {
  $bw.Dispose()
  $fs.Dispose()
}

Write-Host "已生成 WinAtlas 应用图标：$iconsDir"
