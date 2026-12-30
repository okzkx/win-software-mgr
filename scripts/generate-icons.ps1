# 生成「电脑应用管理（WinAtlas）」暖纸墨蓝显示器应用图标（32x32, 128x128, 256x256 PNG 与 5 尺寸 icon.ico）
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing

$repoRoot = Split-Path -Parent $PSScriptRoot
$iconsDir = Join-Path $repoRoot 'src-tauri\icons'
New-Item -ItemType Directory -Force -Path $iconsDir | Out-Null

function New-RoundedRectPath([float]$X, [float]$Y, [float]$W, [float]$H, [float]$R) {
  $path = New-Object System.Drawing.Drawing2D.GraphicsPath
  $r = [Math]::Min($R, [Math]::Min($W, $H) * 0.5)
  if ($r -le 0.05) {
    $path.AddRectangle((New-Object System.Drawing.RectangleF($X, $Y, $W, $H)))
    return $path
  }
  $d = $r * 2.0
  $path.AddArc($X, $Y, $d, $d, 180, 90)
  $path.AddArc($X + $W - $d, $Y, $d, $d, 270, 90)
  $path.AddArc($X + $W - $d, $Y + $H - $d, $d, $d, 0, 90)
  $path.AddArc($X, $Y + $H - $d, $d, $d, 90, 90)
  $path.CloseFigure()
  return $path
}

function Fill-RoundedRect($Graphics, $Brush, [float]$X, [float]$Y, [float]$W, [float]$H, [float]$R) {
  $p = New-RoundedRectPath $X $Y $W $H $R
  try {
    $Graphics.FillPath($Brush, $p)
  } finally {
    $p.Dispose()
  }
}

function New-WinAtlasIconBitmap([int]$Size) {
  $bmp = New-Object System.Drawing.Bitmap($Size, $Size, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
  $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
  $g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
  $g.Clear([System.Drawing.Color]::Transparent)

  $s = [float]($Size / 128.0)

  # 1. 深墨蓝渐层圆角底板与暖纸细描边
  $bgPath = New-RoundedRectPath (8 * $s) (8 * $s) (112 * $s) (112 * $s) (28 * $s)
  $bgBrush = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
    (New-Object System.Drawing.PointF((8 * $s), (8 * $s))),
    (New-Object System.Drawing.PointF((120 * $s), (120 * $s))),
    ([System.Drawing.Color]::FromArgb(255, 30, 95, 156)),
    ([System.Drawing.Color]::FromArgb(255, 17, 54, 92))
  )
  $g.FillPath($bgBrush, $bgPath)

  $borderPen = New-Object System.Drawing.Pen(
    ([System.Drawing.Color]::FromArgb(230, 248, 244, 216)),
    [Math]::Max(1.0, 3.5 * $s)
  )
  $g.DrawPath($borderPen, $bgPath)

  # 2. 显示器底座颈部与托盘
  $neckBrush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(255, 229, 223, 198))
  $ivoryBrush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(255, 252, 252, 243))
  Fill-RoundedRect $g $neckBrush (56 * $s) (83 * $s) (16 * $s) (14 * $s) (2 * $s)
  Fill-RoundedRect $g $ivoryBrush (38 * $s) (95 * $s) (52 * $s) (9 * $s) (4.5 * $s)

  # 3. 象牙暖白显示器机身
  Fill-RoundedRect $g $ivoryBrush (21 * $s) (23 * $s) (86 * $s) (63 * $s) (11 * $s)

  # 4. 深墨蓝屏幕底槽
  $scrBrush = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
    (New-Object System.Drawing.PointF((28 * $s), (30 * $s))),
    (New-Object System.Drawing.PointF((100 * $s), (79 * $s))),
    ([System.Drawing.Color]::FromArgb(255, 21, 65, 107)),
    ([System.Drawing.Color]::FromArgb(255, 13, 41, 69))
  )
  Fill-RoundedRect $g $scrBrush (28 * $s) (30 * $s) (72 * $s) (49 * $s) (6 * $s)

  # 5. 屏幕内三色应用归属模块：暖纸主力应用 + 翠绿已归属 + 暖琥珀体检
  $paperBrush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(255, 248, 244, 216))
  $emeraldBrush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(255, 52, 211, 153))
  $amberBrush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(255, 245, 184, 65))

  Fill-RoundedRect $g $paperBrush (34 * $s) (36 * $s) (28 * $s) (37 * $s) (4.5 * $s)
  # 仅在 >= 48px 时绘制左侧卡片内微条，保证 16px/32px 小尺寸下色块极致干净利落
  if ($Size -ge 48) {
    $lineBrush1 = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(215, 27, 86, 142))
    $lineBrush2 = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(140, 27, 86, 142))
    $lineBrush3 = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(95, 27, 86, 142))
    Fill-RoundedRect $g $lineBrush1 (39 * $s) (43 * $s) (18 * $s) (4 * $s) (2 * $s)
    Fill-RoundedRect $g $lineBrush2 (39 * $s) (51 * $s) (13 * $s) (4 * $s) (2 * $s)
    Fill-RoundedRect $g $lineBrush3 (39 * $s) (59 * $s) (16 * $s) (4 * $s) (2 * $s)
    $lineBrush3.Dispose(); $lineBrush2.Dispose(); $lineBrush1.Dispose()
  }

  Fill-RoundedRect $g $emeraldBrush (66 * $s) (36 * $s) (28 * $s) (16.5 * $s) (4 * $s)
  Fill-RoundedRect $g $amberBrush (66 * $s) (56.5 * $s) (28 * $s) (16.5 * $s) (4 * $s)

  $amberBrush.Dispose(); $emeraldBrush.Dispose(); $paperBrush.Dispose()
  $scrBrush.Dispose(); $ivoryBrush.Dispose(); $neckBrush.Dispose()
  $borderPen.Dispose(); $bgBrush.Dispose(); $bgPath.Dispose(); $g.Dispose()
  return $bmp
}

$pngOutputs = @{
  32  = '32x32.png'
  128 = '128x128.png'
  256 = '128x128@2x.png'
}

# 生成多尺寸 ICO（16 / 32 / 48 / 128 / 256），兼顾小列表锐利度与高 DPI 桌面清晰度
$icoSizes = @(16, 32, 48, 128, 256)
$pngBytesList = @()

foreach ($sz in $icoSizes) {
  $bmp = New-WinAtlasIconBitmap -Size $sz
  if ($pngOutputs.ContainsKey($sz)) {
    $outPath = Join-Path $iconsDir $pngOutputs[$sz]
    $bmp.Save($outPath, [System.Drawing.Imaging.ImageFormat]::Png)
  }
  $ms = New-Object System.IO.MemoryStream
  $bmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
  $pngBytesList += @{ Size = $sz; Bytes = $ms.ToArray() }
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

Write-Host "已生成「电脑应用管理」全套应用图标：$iconsDir"
