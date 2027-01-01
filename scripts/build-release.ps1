[CmdletBinding()]
param(
  [ValidateSet('all', 'ui', 'mcp', 'desktop')]
  [string]$Target = 'all',
  [switch]$Force,
  [switch]$CheckOnly
)

$ErrorActionPreference = 'Stop'

# 若本机默认 Rust 工具链为 32 位（i686）且已安装 x64 工具链，自动切换至 x64 避免架构错配
if ([string]::IsNullOrWhiteSpace($env:RUSTUP_TOOLCHAIN)) {
  $rustup = Get-Command rustup -ErrorAction SilentlyContinue
  if ($rustup) {
    $prevEap = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    $activeTc = (& rustup show active-toolchain 2>$null) -join ' '
    $installedTc = (& rustup toolchain list 2>$null) -join "`n"
    $ErrorActionPreference = $prevEap
    if ($activeTc -match 'i686' -and $installedTc -match 'stable-x86_64-pc-windows-msvc') {
      $env:RUSTUP_TOOLCHAIN = 'stable-x86_64-pc-windows-msvc'
      Write-Host "[增量构建] 自动切换至 64 位工具链：$env:RUSTUP_TOOLCHAIN"
    }
  }
}

$repoRoot = Split-Path -Parent $PSScriptRoot
$cachePath = Join-Path $repoRoot 'target\.incremental-build-cache.json'
$releaseDir = Join-Path $repoRoot 'target\release'
$cacheVersion = 1

function Collect-FilesRecursive([string]$BaseDir, [string[]]$ExcludeDirNames) {
  $result = New-Object System.Collections.Generic.List[string]
  if (-not (Test-Path -LiteralPath $BaseDir)) { return $result }
  $stack = New-Object System.Collections.Generic.Stack[string]
  $stack.Push($BaseDir)
  while ($stack.Count -gt 0) {
    $dir = $stack.Pop()
    foreach ($sub in [System.IO.Directory]::GetDirectories($dir)) {
      $name = [System.IO.Path]::GetFileName($sub)
      if ($ExcludeDirNames -contains $name) { continue }
      $stack.Push($sub)
    }
    foreach ($file in [System.IO.Directory]::GetFiles($dir)) {
      $result.Add($file)
    }
  }
  return $result
}

function Compute-TreeFingerprint([string]$RootDir, [string[]]$RelFiles, [string[]]$RelDirs, [string[]]$ExcludeDirs) {
  $allFiles = New-Object System.Collections.Generic.List[string]
  foreach ($rf in $RelFiles) {
    $full = Join-Path $RootDir $rf
    if (Test-Path -LiteralPath $full -PathType Leaf) { $allFiles.Add($full) }
  }
  foreach ($rd in $RelDirs) {
    $found = Collect-FilesRecursive -BaseDir (Join-Path $RootDir $rd) -ExcludeDirNames $ExcludeDirs
    foreach ($f in $found) { $allFiles.Add($f) }
  }

  $rootPrefix = $RootDir.TrimEnd('\', '/') + [System.IO.Path]::DirectorySeparatorChar
  $sorted = $allFiles | ForEach-Object {
    $rel = $_
    if ($rel.StartsWith($rootPrefix, [System.StringComparison]::OrdinalIgnoreCase)) {
      $rel = $rel.Substring($rootPrefix.Length)
    }
    [pscustomobject]@{ Rel = $rel.Replace('\', '/'); Full = $_ }
  } | Sort-Object -Property Rel -Unique

  $sha = [System.Security.Cryptography.SHA256]::Create()
  $utf8 = [System.Text.UTF8Encoding]::new($false)
  try {
    $hdr = $utf8.GetBytes("wa-inc-v$cacheVersion`n")
    [void]$sha.TransformBlock($hdr, 0, $hdr.Length, $null, 0)
    foreach ($pair in $sorted) {
      $pb = $utf8.GetBytes("FILE:$($pair.Rel)`0")
      [void]$sha.TransformBlock($pb, 0, $pb.Length, $null, 0)
      $cb = [System.IO.File]::ReadAllBytes($pair.Full)
      if ($cb.Length -gt 0) { [void]$sha.TransformBlock($cb, 0, $cb.Length, $null, 0) }
      $sep = [byte[]]@(0x0A)
      [void]$sha.TransformBlock($sep, 0, 1, $null, 0)
    }
    [void]$sha.TransformFinalBlock([byte[]]@(), 0, 0)
    return ([System.BitConverter]::ToString($sha.Hash) -replace '-', '').ToLowerInvariant()
  } finally {
    $sha.Dispose()
  }
}

function Load-BuildCache([string]$Path) {
  $map = @{}
  if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) { return $map }
  try {
    $obj = Get-Content -LiteralPath $Path -Raw -Encoding UTF8 | ConvertFrom-Json
    if ($null -ne $obj -and $obj.version -eq $cacheVersion -and $null -ne $obj.targets) {
      foreach ($prop in $obj.targets.PSObject.Properties) {
        $map[$prop.Name] = [string]$prop.Value.hash
      }
    }
  } catch {
    Write-Warning "[增量构建] 缓存异常，将重建：$Path"
  }
  return $map
}

function Save-BuildCache([string]$Path, [hashtable]$Map) {
  $dir = Split-Path -Parent $Path
  if (-not (Test-Path -LiteralPath $dir)) { New-Item -ItemType Directory -Force -Path $dir | Out-Null }
  $targetsObj = [ordered]@{}
  foreach ($k in ($Map.Keys | Sort-Object)) {
    $targetsObj[$k] = [ordered]@{
      hash    = $Map[$k]
      builtAt = (Get-Date).ToString('yyyy-MM-ddTHH:mm:ssK')
    }
  }
  $json = ConvertTo-Json -InputObject ([ordered]@{ version = $cacheVersion; targets = $targetsObj }) -Depth 5
  [System.IO.File]::WriteAllText($Path, $json + "`r`n", [System.Text.UTF8Encoding]::new($false))
}

function Test-FileLocked([string]$FilePath) {
  if (-not (Test-Path -LiteralPath $FilePath -PathType Leaf)) { return $false }
  try {
    $fs = [System.IO.File]::Open($FilePath, [System.IO.FileMode]::Open, [System.IO.FileAccess]::ReadWrite, [System.IO.FileShare]::None)
    $fs.Close(); $fs.Dispose()
    return $false
  } catch {
    return $true
  }
}

function Evacuate-LockedBinary([string]$Dir, [string]$ExeName) {
  if (-not (Test-Path -LiteralPath $Dir)) { return }
  Get-ChildItem -LiteralPath $Dir -Filter "$ExeName.old*" -File -ErrorAction SilentlyContinue | ForEach-Object {
    try { Remove-Item -LiteralPath $_.FullName -Force -ErrorAction Stop } catch {}
  }
  $exePath = Join-Path $Dir $ExeName
  if (Test-FileLocked $exePath) {
    $stamp = (Get-Date).ToString('yyyyMMdd-HHmmss')
    $backup = Join-Path $Dir "$ExeName.old.$stamp"
    Write-Host "[增量构建] 检测到运行中进程占用 $ExeName，执行同卷更名避让 -> $(Split-Path -Leaf $backup)"
    Rename-Item -LiteralPath $exePath -NewName (Split-Path -Leaf $backup) -Force
  }
}

Push-Location $repoRoot
try {
  $cache = Load-BuildCache $cachePath
  $excludeDirs = @('node_modules', 'target', 'dist', '.git', 'gen')

  $uiHash = Compute-TreeFingerprint $repoRoot `
    @('package.json', 'package-lock.json', 'tsconfig.json', 'vite.config.ts', 'vite.agy.config.ts') `
    @('ui') $excludeDirs
  $mcpHash = Compute-TreeFingerprint $repoRoot `
    @('Cargo.toml', 'Cargo.lock', 'rust-toolchain.toml') `
    @('src') $excludeDirs
  $desktopHash = Compute-TreeFingerprint $repoRoot `
    @('Cargo.toml', 'Cargo.lock', 'rust-toolchain.toml', 'dist\index.html') `
    @('src', 'src-tauri') $excludeDirs

  $uiOutReady = (Test-Path -LiteralPath (Join-Path $repoRoot 'dist\index.html')) -and (Test-Path -LiteralPath (Join-Path $repoRoot 'dist\agy-app.html'))
  $mcpOutReady = Test-Path -LiteralPath (Join-Path $releaseDir 'win-software-mgr-mcp.exe')
  $desktopOutReady = Test-Path -LiteralPath (Join-Path $releaseDir 'win-software-mgr.exe')

  $needUi = ($Target -in @('all', 'ui')) -and ($Force -or (-not $uiOutReady) -or ($cache['ui'] -ne $uiHash))
  $needMcp = ($Target -in @('all', 'mcp')) -and ($Force -or (-not $mcpOutReady) -or ($cache['mcp'] -ne $mcpHash))
  $needDesktop = ($Target -in @('all', 'desktop')) -and ($Force -or $needUi -or (-not $desktopOutReady) -or ($cache['desktop'] -ne $desktopHash))

  if ($CheckOnly) {
    Write-Host "UI      : $(if ($needUi) { 'NEEDS BUILD' } else { 'UP-TO-DATE' })"
    Write-Host "MCP     : $(if ($needMcp) { 'NEEDS BUILD' } else { 'UP-TO-DATE' })"
    Write-Host "Desktop : $(if ($needDesktop) { 'NEEDS BUILD' } else { 'UP-TO-DATE' })"
    return
  }

  if ($needUi) {
    Write-Host '[1/3] 构建前端双产物（dist/ 与单文件 dist/agy-app.html）...'
    npm run build:all
    if ($LASTEXITCODE -ne 0) { throw '前端双产物构建失败' }
    $agySize = (Get-Item (Join-Path $repoRoot 'dist\agy-app.html')).Length
    if ($agySize -gt 10 * 1024 * 1024) {
      throw "dist/agy-app.html 超过 10 MiB 限制（$agySize bytes）"
    }
    Write-Host ("      dist/agy-app.html 体积：{0:N2} KB" -f ($agySize / 1024.0))
    $cache['ui'] = $uiHash
    # 重算含新 dist 的 desktop 指纹
    $desktopHash = Compute-TreeFingerprint $repoRoot `
      @('Cargo.toml', 'Cargo.lock', 'rust-toolchain.toml', 'dist\index.html') `
      @('src', 'src-tauri') $excludeDirs
  } else {
    Write-Host '[1/3] 前端双产物命中指纹缓存，跳过构建。'
  }

  if ($needMcp) {
    Write-Host '[2/3] 构建纯 Rust 无头 MCP 服务端 win-software-mgr-mcp.exe...'
    Evacuate-LockedBinary $releaseDir 'win-software-mgr-mcp.exe'
    cargo build --release -p win-software-mgr --bin win-software-mgr-mcp
    if ($LASTEXITCODE -ne 0) { throw 'win-software-mgr-mcp.exe 构建失败' }
    $cache['mcp'] = $mcpHash
  } else {
    Write-Host '[2/3] win-software-mgr-mcp.exe 命中指纹缓存，跳过构建。'
  }

  if ($needDesktop) {
    Write-Host '[3/3] 构建 Tauri v2 独立桌面应用 win-software-mgr.exe（内嵌 dist/）...'
    Evacuate-LockedBinary $releaseDir 'win-software-mgr.exe'
    cargo build --release -p win-software-mgr-desktop --features custom-protocol
    if ($LASTEXITCODE -ne 0) { throw 'win-software-mgr.exe 构建失败' }
    $cache['desktop'] = $desktopHash
  } else {
    Write-Host '[3/3] win-software-mgr.exe 命中指纹缓存，跳过构建。'
  }

  Save-BuildCache $cachePath $cache
  Write-Host '=== WinAtlas 双宿 Release 构建完成 ==='
  Write-Host ("  Desktop : {0}" -f (Join-Path $releaseDir 'win-software-mgr.exe'))
  Write-Host ("  MCP Bin : {0}" -f (Join-Path $releaseDir 'win-software-mgr-mcp.exe'))
  Write-Host ("  MCP UI  : {0}" -f (Join-Path $repoRoot 'dist\agy-app.html'))
} finally {
  Pop-Location
}
