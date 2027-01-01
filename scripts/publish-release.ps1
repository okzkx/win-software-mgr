[CmdletBinding()]
param(
  [Parameter(Mandatory = $true)]
  [string]$Version,
  [string]$Repo = 'okzkx/win-software-mgr',
  [string]$DistDir = '',
  [string]$TokenFile = '',
  [string]$ApiBase = 'https://api.github.com',
  [string]$UploadBase = 'https://uploads.github.com',
  [switch]$Draft,
  [switch]$SkipTagPush,
  [switch]$DryRun
)

$ErrorActionPreference = 'Stop'
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
[Net.ServicePointManager]::Expect100Continue = $false

$repoRoot = Split-Path -Parent $PSScriptRoot

$cleanVer = $Version.Trim().TrimStart('v', 'V')
if ($cleanVer -notmatch '^(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*))?(?:\+([0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*))?$') {
  throw "无效的 SemVer 版本号：$Version（示例：0.2.0 或 0.3.0-beta.1）"
}
$isPrerelease = $cleanVer.Contains('-')
$tag = "v$cleanVer"

if ([string]::IsNullOrWhiteSpace($DistDir)) {
  $DistDir = Join-Path $repoRoot "target\release-dist\$tag"
}
if ([string]::IsNullOrWhiteSpace($TokenFile)) {
  $TokenFile = Join-Path $repoRoot '.env.release'
}

function Resolve-ProjectToken([string]$EnvFilePath, [bool]$AllowMissing = $false) {
  if (-not [string]::IsNullOrWhiteSpace($env:WINATLAS_RELEASE_TOKEN)) {
    return @{ Token = $env:WINATLAS_RELEASE_TOKEN.Trim(); Source = '环境变量 WINATLAS_RELEASE_TOKEN' }
  }
  if (Test-Path -LiteralPath $EnvFilePath -PathType Leaf) {
    $lines = Get-Content -LiteralPath $EnvFilePath -Encoding UTF8
    foreach ($line in $lines) {
      $trim = $line.Trim()
      if ([string]::IsNullOrWhiteSpace($trim) -or $trim.StartsWith('#')) { continue }
      if ($trim -match '^(?:export\s+)?(WINATLAS_RELEASE_TOKEN|GITHUB_TOKEN|GH_TOKEN)\s*=\s*(.+)$') {
        $val = $Matches[2].Trim()
        if (($val.StartsWith('"') -and $val.EndsWith('"')) -or ($val.StartsWith("'") -and $val.EndsWith("'"))) {
          $val = $val.Substring(1, $val.Length - 2)
        }
        $val = $val.Trim()
        if (-not [string]::IsNullOrWhiteSpace($val)) {
          return @{ Token = $val; Source = "项目令牌文件 $(Split-Path -Leaf $EnvFilePath) ($($Matches[1]))" }
        }
      }
    }
  }
  if (-not [string]::IsNullOrWhiteSpace($env:GITHUB_TOKEN)) {
    return @{ Token = $env:GITHUB_TOKEN.Trim(); Source = '环境变量 GITHUB_TOKEN' }
  }
  if (-not [string]::IsNullOrWhiteSpace($env:GH_TOKEN)) {
    return @{ Token = $env:GH_TOKEN.Trim(); Source = '环境变量 GH_TOKEN' }
  }
  $ghCmd = Get-Command gh -ErrorAction SilentlyContinue
  if ($ghCmd) {
    try {
      $prevEap = $ErrorActionPreference
      $ErrorActionPreference = 'Continue'
      $ghTok = (& gh auth token 2>$null)
      $ghOk = ($LASTEXITCODE -eq 0 -and -not [string]::IsNullOrWhiteSpace(($ghTok -join '').Trim()))
      $ErrorActionPreference = $prevEap
      if ($ghOk) {
        return @{ Token = ($ghTok -join '').Trim(); Source = '本机 gh CLI 已登录凭据' }
      }
    } catch {
      $ErrorActionPreference = 'Stop'
    }
  }
  if ($AllowMissing) {
    return $null
  }
  throw "未检测到可用的项目发布令牌！请复制 .env.release.example 为 .env.release 并填入 WINATLAS_RELEASE_TOKEN（仅授权 $Repo 的 Fine-grained PAT，需 Contents: Read and write 权限），或设置同名环境变量。"
}

function Verify-StagedChecksums([string]$Dir) {
  $sumsFile = Join-Path $Dir 'SHA256SUMS.txt'
  if (-not (Test-Path -LiteralPath $sumsFile -PathType Leaf)) {
    throw "缺少校验和清单：$sumsFile"
  }
  $lines = Get-Content -LiteralPath $sumsFile -Encoding UTF8 | Where-Object { -not [string]::IsNullOrWhiteSpace($_) }
  if ($lines.Count -eq 0) {
    throw 'SHA256SUMS.txt 内容为空'
  }
  foreach ($line in $lines) {
    if ($line -match '^([0-9a-fA-F]{64})\s+\*?(.+)$') {
      $expected = $Matches[1].ToLowerInvariant()
      $name = $Matches[2].Trim()
      $full = Join-Path $Dir $name
      if (-not (Test-Path -LiteralPath $full -PathType Leaf)) {
        throw "SHA256SUMS.txt 声明的产物缺失：$full"
      }
      $actual = (Get-FileHash -LiteralPath $full -Algorithm SHA256).Hash.ToLowerInvariant()
      if ($actual -ne $expected) {
        throw "产物校验和不一致：$name（期望 $expected，实际 $actual）"
      }
    }
  }
}

function Get-HttpStatusCode($ErrorRecord) {
  try {
    if ($null -ne $ErrorRecord.Exception.Response -and $null -ne $ErrorRecord.Exception.Response.StatusCode) {
      return [int]$ErrorRecord.Exception.Response.StatusCode
    }
  } catch {}
  return 0
}

function Invoke-GitHubJson(
  [string]$Method,
  [string]$Uri,
  [hashtable]$Headers,
  [hashtable]$BodyObject = $null
) {
  if ($null -ne $BodyObject) {
    $json = ConvertTo-Json -InputObject $BodyObject -Depth 3 -Compress
    $bytes = [System.Text.Encoding]::UTF8.GetBytes($json)
    return Invoke-RestMethod -Method $Method -Uri $Uri -Headers $Headers -Body $bytes -ContentType 'application/json; charset=utf-8' -TimeoutSec 60 -DisableKeepAlive
  }
  return Invoke-RestMethod -Method $Method -Uri $Uri -Headers $Headers -TimeoutSec 60 -DisableKeepAlive
}

function Get-AssetContentType([string]$FileName) {
  $ext = [System.IO.Path]::GetExtension($FileName).ToLowerInvariant()
  switch ($ext) {
    '.json' { return 'application/json' }
    '.txt'  { return 'text/plain; charset=utf-8' }
    '.md'   { return 'text/markdown; charset=utf-8' }
    default { return 'application/octet-stream' }
  }
}

if (-not (Test-Path -LiteralPath $DistDir -PathType Container)) {
  throw "未找到待发布产物目录：$DistDir（请先运行 scripts/build-installer.ps1 -Version $cleanVer）"
}

$manifestName = if ($isPrerelease) { 'beta.json' } else { 'latest.json' }
$requiredAssets = @(
  (Join-Path $DistDir "WinAtlas_${cleanVer}_x64-setup.exe"),
  (Join-Path $DistDir "WinAtlas_${cleanVer}_x64.exe"),
  (Join-Path $DistDir $manifestName),
  (Join-Path $DistDir 'SHA256SUMS.txt')
)
$optionalMcp = Join-Path $DistDir 'win-software-mgr-mcp.exe'
$notesFile = Join-Path $DistDir 'release-notes.md'

foreach ($f in $requiredAssets) {
  if (-not (Test-Path -LiteralPath $f -PathType Leaf)) {
    throw "缺少必传发布资产：$f"
  }
}
if (-not (Test-Path -LiteralPath $notesFile -PathType Leaf)) {
  throw "缺少发版说明文件：$notesFile"
}

Verify-StagedChecksums -Dir $DistDir

$uploadFiles = @($requiredAssets)
if (Test-Path -LiteralPath $optionalMcp -PathType Leaf) {
  $uploadFiles += $optionalMcp
}

$tokenInfo = Resolve-ProjectToken -EnvFilePath $TokenFile -AllowMissing ([bool]$DryRun)
Write-Host "[发布] 目标仓库：$Repo"
Write-Host "[发布] 版本标签：$tag（通道：$(if ($isPrerelease) { 'beta / prerelease' } else { 'stable / latest' })）"
if ($null -ne $tokenInfo) {
  Write-Host "[发布] 凭据来源：$($tokenInfo.Source)"
} else {
  Write-Host '[发布] 凭据来源：未配置（DryRun 模式仅执行资产与校验和预检；正式发布请配置 .env.release 或推送 tag 触发 GitHub Actions）'
}
Write-Host '[发布] 待上传资产（已通过 SHA-256 复验）：'
foreach ($u in $uploadFiles) {
  $sizeMb = [Math]::Round((Get-Item -LiteralPath $u).Length / 1MB, 2)
  Write-Host ("  - {0,-38} {1,7:N2} MiB" -f (Split-Path -Leaf $u), $sizeMb)
}

if ($DryRun) {
  Write-Host '[发布] DryRun 演练完成（未推送标签，未修改远端 Release）。'
  exit 0
}

$apiRoot = $ApiBase.TrimEnd('/')
$uploadRoot = $UploadBase.TrimEnd('/')
$apiHeaders = @{
  Authorization          = "Bearer $($tokenInfo.Token)"
  Accept                 = 'application/vnd.github+json'
  'X-GitHub-Api-Version' = '2022-11-28'
  'User-Agent'           = "win-software-mgr-release/$cleanVer"
}

Push-Location $repoRoot
try {
  # 1. 创建并推送附注标签（严禁无感篡改指向旧提交的既有标签）
  if (-not $SkipTagPush) {
    $headSha = ((& git rev-parse HEAD) -join '').Trim()
    $hasLocalTag = ((& git tag -l $tag) -join '').Trim()
    if (-not [string]::IsNullOrWhiteSpace($hasLocalTag)) {
      $existingTagSha = ((& git rev-list -n 1 $tag) -join '').Trim()
      if ($existingTagSha -ne $headSha) {
        throw "本地标签 $tag 已存在且指向提交 $existingTagSha（与当前 HEAD $headSha 不一致），为防止误覆盖已中止。"
      }
      Write-Host "[发布] 本地标签 $tag 已指向当前 HEAD（$($headSha.Substring(0, 7))），直接复用。"
    } else {
      $tagMsgFile = Join-Path $env:TEMP "wa-tag-$cleanVer.txt"
      [System.IO.File]::WriteAllText($tagMsgFile, "Release $tag`n", [System.Text.UTF8Encoding]::new($false))
      try {
        & git tag -a $tag -F $tagMsgFile
        if ($LASTEXITCODE -ne 0) { throw "创建 Git 附注标签 $tag 失败" }
      } finally {
        Remove-Item -LiteralPath $tagMsgFile -Force -ErrorAction SilentlyContinue
      }
      Write-Host "[发布] 已创建附注标签 $tag -> $($headSha.Substring(0, 7))"
    }

    Write-Host "[发布] 正在推送标签 $tag 至 origin..."
    $prevEap = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    $basic = [Convert]::ToBase64String([System.Text.Encoding]::ASCII.GetBytes("x-access-token:$($tokenInfo.Token)"))
    & git -c "http.extraHeader=AUTHORIZATION: basic $basic" push origin $tag
    $pushed = ($LASTEXITCODE -eq 0)
    if (-not $pushed) {
      & git push origin $tag
      $pushed = ($LASTEXITCODE -eq 0)
    }
    $ErrorActionPreference = $prevEap
    if (-not $pushed) { throw "推送标签 $tag 到远端 origin 失败" }
  }

  # 2. 通过 GitHub Releases REST API 创建或更新 Release（不依赖外部 gh CLI）
  # 使用 .NET ReadAllText 读取纯 CLR String，避免 Windows PowerShell 5.1 Get-Content 附加 PSPath/PSDrive 导致 ConvertTo-Json 畸变
  $notesBody = [System.IO.File]::ReadAllText($notesFile, [System.Text.Encoding]::UTF8)
  $tagEndpoint = "$apiRoot/repos/$Repo/releases/tags/$([Uri]::EscapeDataString($tag))"
  $releaseObj = $null
  try {
    $releaseObj = Invoke-GitHubJson -Method 'Get' -Uri $tagEndpoint -Headers $apiHeaders
  } catch {
    $code = Get-HttpStatusCode $_
    if ($code -ne 404) {
      throw "查询远端 Release $tag 失败（HTTP $code）：$($_.Exception.Message)"
    }
  }

  $payload = @{
    tag_name    = $tag
    name        = "WinAtlas $tag"
    body        = $notesBody
    draft       = [bool]$Draft
    prerelease  = [bool]$isPrerelease
    make_latest = $(if ($isPrerelease -or $Draft) { 'false' } else { 'true' })
  }

  if ($null -eq $releaseObj) {
    Write-Host "[发布] 正在创建 GitHub Release $tag..."
    $releaseObj = Invoke-GitHubJson -Method 'Post' -Uri "$apiRoot/repos/$Repo/releases" -Headers $apiHeaders -BodyObject $payload
  } else {
    Write-Host "[发布] GitHub Release $tag 已存在（id=$($releaseObj.id)），更新说明与元数据..."
    $releaseObj = Invoke-GitHubJson -Method 'Patch' -Uri "$apiRoot/repos/$Repo/releases/$($releaseObj.id)" -Headers $apiHeaders -BodyObject $payload
  }

  $releaseId = $releaseObj.id
  if (-not $releaseId) {
    throw 'GitHub API 返回的 Release 缺少 id 字段'
  }

  # 3. 逐个上传资产（若同名资产已存在则先删后传实现幂等覆盖）
  $existingAssets = @()
  if ($null -ne $releaseObj.assets) {
    $existingAssets = @($releaseObj.assets)
  }

  $uploadedSummary = @()
  foreach ($filePath in $uploadFiles) {
    $fileName = Split-Path -Leaf $filePath
    $old = $existingAssets | Where-Object { $_.name -eq $fileName } | Select-Object -First 1
    if ($null -ne $old -and $old.id) {
      Write-Host "[发布] 覆盖更新已有资产：$fileName"
      [void](Invoke-RestMethod -Method 'Delete' -Uri "$apiRoot/repos/$Repo/releases/assets/$($old.id)" -Headers $apiHeaders -TimeoutSec 60 -DisableKeepAlive)
    }

    $uploadUri = "$uploadRoot/repos/$Repo/releases/$releaseId/assets?name=$([Uri]::EscapeDataString($fileName))"
    $contentType = Get-AssetContentType $fileName
    Write-Host "[发布] 正在上传：$fileName ..."
    $assetResp = Invoke-RestMethod -Method 'Post' -Uri $uploadUri -Headers $apiHeaders -InFile $filePath -ContentType $contentType -TimeoutSec 300 -DisableKeepAlive
    $uploadedSummary += [pscustomobject]@{
      Name = $assetResp.name
      Size = $assetResp.size
    }
  }

  Write-Host ''
  Write-Host "[发布成功] Release 地址：$($releaseObj.html_url)"
  Write-Host "[发布成功] 标签：$($releaseObj.tag_name) | 草稿：$($releaseObj.draft) | 预发布：$($releaseObj.prerelease)"
  Write-Host '[发布成功] 已上传资产清单：'
  foreach ($item in $uploadedSummary) {
    $mb = [Math]::Round([double]$item.Size / 1MB, 2)
    Write-Host ("  - {0,-38} {1,7:N2} MiB ({2} bytes)" -f $item.Name, $mb, $item.Size)
  }
} finally {
  Pop-Location
}
